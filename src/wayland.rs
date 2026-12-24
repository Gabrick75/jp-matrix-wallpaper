//! Camada de fundo em cada monitor: superfícies, escala, buffers e ritmo dos quadros.

use std::{
    error::Error,
    rc::Rc,
    time::{Duration, Instant},
};

use calloop::{
    EventLoop, LoopHandle,
    signals::{Signal, Signals},
    timer::{TimeoutAction, Timer},
};
use calloop_wayland_source::WaylandSource;
use cosmic_protocols::session_lock_layer::v1::client::cosmic_session_lock_layer_manager_v1::CosmicSessionLockLayerManagerV1;
use fastrand::Rng;
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_compositor, delegate_layer, delegate_output, delegate_registry, delegate_shm,
    output::{OutputHandler, OutputState},
    reexports::protocols::wp::{
        fractional_scale::v1::client::{
            wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
            wp_fractional_scale_v1::{self, WpFractionalScaleV1},
        },
        viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure, SurfaceKind,
        },
    },
    shm::{
        Shm, ShmHandler,
        slot::{Buffer, SlotPool},
    },
};
use wayland_client::{
    Connection, Dispatch, QueueHandle, delegate_noop,
    globals::registry_queue_init,
    protocol::{wl_output, wl_shm, wl_surface::WlSurface},
};

use crate::{
    config::Config,
    font::{Atlas, FontSource},
    rain::Rain,
    render::{BYTES_PER_PIXEL, Palette, Shadow},
};

/// O protocolo de escala fracionada conta em 120 avos.
const SCALE_ONE: u32 = 120;
const MAX_BUFFERS: usize = 3;
/// Evita saltos na animação depois de um período sem quadros.
const MAX_STEP: Duration = Duration::from_millis(100);
/// Na mesma camada, a superfície mais nova fica por cima. A espera deixa o papel de parede
/// do sistema (como o cosmic-bg) criar a dele antes, no login e ao conectar um monitor.
const COVER_DELAY: Duration = Duration::from_secs(2);

/// Executa até receber SIGINT ou SIGTERM.
pub fn run(config: Config) -> Result<(), Box<dyn Error>> {
    let font = FontSource::locate(config.font.as_deref())?;
    // Valida a fonte antes de criar qualquer superfície.
    let atlas = Rc::new(Atlas::new(&font, config.font_size)?);

    let connection = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init(&connection)?;
    let qh = queue.handle();
    let mut event_loop = EventLoop::try_new()?;

    let mut app = App {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        compositor: CompositorState::bind(&globals, &qh)?,
        layer_shell: LayerShell::bind(&globals, &qh)?,
        shm: Shm::bind(&globals, &qh)?,
        scaling: globals
            .bind(&qh, 1..=1, ())
            .ok()
            .zip(globals.bind(&qh, 1..=1, ()).ok())
            .map(|(viewporter, fractional)| Scaling { viewporter, fractional }),
        lock_screen: globals.bind(&qh, 1..=1, ()).ok(),
        handle: event_loop.handle(),
        interval: Duration::from_secs(1) / config.fps,
        palette: Palette::new(config.color),
        atlases: vec![(SCALE_ONE, atlas)],
        wallpapers: Vec::new(),
        font,
        config,
    };

    let stop = event_loop.get_signal();
    let signals = Signals::new(&[Signal::SIGINT, Signal::SIGTERM])?;
    event_loop.handle().insert_source(signals, move |_, _, _| stop.stop())?;
    WaylandSource::new(connection, queue).insert(event_loop.handle())?;

    event_loop.run(None, &mut app, |_| {})?;
    Ok(())
}

struct App {
    registry: RegistryState,
    outputs: OutputState,
    compositor: CompositorState,
    layer_shell: LayerShell,
    shm: Shm,
    /// Ausente se o compositor só oferecer escala inteira.
    scaling: Option<Scaling>,
    /// Extensão do COSMIC que mantém a camada visível com a sessão bloqueada.
    lock_screen: Option<CosmicSessionLockLayerManagerV1>,
    handle: LoopHandle<'static, App>,
    interval: Duration,
    palette: Palette,
    /// Um atlas por escala em uso, compartilhado entre monitores.
    atlases: Vec<(u32, Rc<Atlas>)>,
    wallpapers: Vec<Wallpaper>,
    font: FontSource,
    config: Config,
}

struct Scaling {
    viewporter: WpViewporter,
    fractional: WpFractionalScaleManagerV1,
}

/// O que falta acontecer antes do próximo quadro.
#[derive(PartialEq)]
enum Pending {
    Configure,
    FrameCallback,
    Timer,
}

struct Wallpaper {
    output: wl_output::WlOutput,
    layer: LayerSurface,
    fractional: Option<(WpViewport, WpFractionalScaleV1)>,
    /// Tamanho em pixels lógicos.
    size: (u32, u32),
    /// Escala em 120 avos.
    scale: u32,
    scene: Option<Scene>,
    pending: Pending,
    last_frame: Instant,
    next_frame: Instant,
}

/// Tudo o que depende do tamanho e da escala da superfície.
struct Scene {
    width: usize,
    height: usize,
    atlas: Rc<Atlas>,
    rain: Rain,
    pool: SlotPool,
    buffers: Vec<(Buffer, Shadow)>,
    /// Índice do buffer exibido por último.
    front: Option<usize>,
}

impl App {
    fn find(&mut self, surface: &WlSurface) -> Option<&mut Wallpaper> {
        self.wallpapers.iter_mut().find(|w| w.layer.wl_surface() == surface)
    }

    /// Cria o papel de parede de um monitor após `COVER_DELAY`, se ele ainda existir.
    fn cover(&mut self, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        let qh = qh.clone();
        let result =
            self.handle.insert_source(Timer::from_duration(COVER_DELAY), move |_, _, app| {
                let connected = app.outputs.outputs().any(|o| o == output);
                if connected && !app.wallpapers.iter().any(|w| w.output == output) {
                    let wallpaper = Wallpaper::new(app, &qh, output.clone());
                    app.wallpapers.push(wallpaper);
                }
                TimeoutAction::Drop
            });
        if let Err(error) = result {
            eprintln!("matrix-wallpaper: {error}");
        }
    }

    fn atlas(&mut self, scale: u32) -> Result<Rc<Atlas>, String> {
        if let Some((_, atlas)) = self.atlases.iter().find(|(s, _)| *s == scale) {
            return Ok(atlas.clone());
        }
        let size = self.config.font_size * scale as f32 / SCALE_ONE as f32;
        let atlas = Rc::new(Atlas::new(&self.font, size)?);
        self.atlases.retain(|(_, atlas)| Rc::strong_count(atlas) > 1);
        self.atlases.push((scale, atlas.clone()));
        Ok(atlas)
    }

    /// Recria a cena após uma mudança de tamanho ou escala e a exibe.
    fn rebuild(&mut self, qh: &QueueHandle<Self>, surface: &WlSurface) {
        let Some(wallpaper) = self.find(surface) else { return };
        if wallpaper.pending == Pending::Configure {
            return;
        }
        let (size, scale) = (wallpaper.size, wallpaper.scale);
        let scene = self
            .atlas(scale)
            .map_err(Into::into)
            .and_then(|atlas| Scene::new(size, scale, atlas, self.config.density, &self.shm));
        let Some(wallpaper) = self.find(surface) else { return };
        match scene {
            Ok(scene) => wallpaper.scene = Some(scene),
            Err(error) => eprintln!("matrix-wallpaper: {error}"),
        }
        wallpaper.apply_scale();
        self.draw(qh, surface);
    }

    fn draw(&mut self, qh: &QueueHandle<Self>, surface: &WlSurface) {
        let Some(wallpaper) = self.wallpapers.iter_mut().find(|w| w.layer.wl_surface() == surface)
        else {
            return;
        };
        let now = Instant::now();
        let step = now.duration_since(wallpaper.last_frame).min(MAX_STEP);
        wallpaper.last_frame = now;
        wallpaper.next_frame = (wallpaper.next_frame + self.interval).max(now);

        if let Some(scene) = &mut wallpaper.scene {
            scene.rain.advance(step.as_secs_f32());
            if let Err(error) = scene.present(surface, &self.palette) {
                eprintln!("matrix-wallpaper: {error}");
            }
        }
        if wallpaper.pending != Pending::FrameCallback {
            surface.frame(qh, surface.clone());
            wallpaper.pending = Pending::FrameCallback;
        }
        surface.commit();
    }

    /// Agenda o próximo quadro; só é chamada quando o compositor pede um.
    fn schedule(&mut self, qh: &QueueHandle<Self>, surface: &WlSurface) {
        let Some(wallpaper) = self.find(surface) else { return };
        wallpaper.pending = Pending::Timer;
        let timer = Timer::from_deadline(wallpaper.next_frame);
        let (qh, surface) = (qh.clone(), surface.clone());
        let result = self.handle.insert_source(timer, move |_, _, app| {
            // Uma reconfiguração pode ter desenhado antes do prazo.
            if app.find(&surface).is_some_and(|w| w.pending == Pending::Timer) {
                app.draw(&qh, &surface);
            }
            TimeoutAction::Drop
        });
        if let Err(error) = result {
            eprintln!("matrix-wallpaper: {error}");
        }
    }

    fn set_scale(&mut self, qh: &QueueHandle<Self>, surface: &WlSurface, scale: u32) {
        let Some(wallpaper) = self.find(surface) else { return };
        if wallpaper.scale != scale {
            wallpaper.scale = scale;
            self.rebuild(qh, surface);
        }
    }
}

impl Wallpaper {
    fn new(app: &App, qh: &QueueHandle<App>, output: wl_output::WlOutput) -> Self {
        let surface = app.compositor.create_surface(qh);
        // Região de entrada vazia: cliques passam para o que estiver atrás.
        if let Ok(region) = Region::new(&app.compositor) {
            surface.set_input_region(Some(region.wl_region()));
        }
        let fractional = app.scaling.as_ref().map(|scaling| {
            (
                scaling.viewporter.get_viewport(&surface, qh, ()),
                scaling.fractional.get_fractional_scale(&surface, qh, surface.clone()),
            )
        });
        let layer = app.layer_shell.create_layer_surface(
            qh,
            surface,
            Layer::Background,
            Some("matrix-wallpaper"),
            Some(&output),
        );
        layer.set_anchor(Anchor::all());
        layer.set_exclusive_zone(-1);
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        // Sem este pedido, o bloqueio esconde a camada e só o papel de parede do sistema aparece.
        if let (Some(manager), SurfaceKind::Wlr(surface)) = (&app.lock_screen, layer.kind()) {
            manager.set_show_on_lock(surface);
        }
        layer.commit();

        let now = Instant::now();
        Self {
            output,
            layer,
            fractional,
            size: (0, 0),
            scale: SCALE_ONE,
            scene: None,
            pending: Pending::Configure,
            last_frame: now,
            next_frame: now,
        }
    }

    fn apply_scale(&self) {
        match &self.fractional {
            Some((viewport, _)) => viewport.set_destination(self.size.0 as i32, self.size.1 as i32),
            None => self.layer.wl_surface().set_buffer_scale((self.scale / SCALE_ONE) as i32),
        }
    }
}

impl Drop for Wallpaper {
    fn drop(&mut self) {
        if let Some((viewport, fractional)) = &self.fractional {
            viewport.destroy();
            fractional.destroy();
        }
    }
}

impl Scene {
    fn new(
        size: (u32, u32),
        scale: u32,
        atlas: Rc<Atlas>,
        density: f32,
        shm: &Shm,
    ) -> Result<Self, Box<dyn Error>> {
        let (width, height) = (physical(size.0, scale), physical(size.1, scale));
        let columns = width.div_ceil(atlas.cell_width);
        let rows = height.div_ceil(atlas.cell_height);
        let rain = Rain::new(columns, rows, atlas.glyphs(), density, Rng::new());
        let pool = SlotPool::new(width * height * BYTES_PER_PIXEL, shm)?;
        Ok(Self { width, height, atlas, rain, pool, buffers: Vec::new(), front: None })
    }

    /// Atualiza um buffer livre e o anexa à superfície, sem fazer o commit.
    fn present(&mut self, surface: &WlSurface, palette: &Palette) -> Result<(), Box<dyn Error>> {
        let Some(index) = self.free_buffer()? else {
            return Ok(());
        };
        let (rows, cells) = (self.rain.rows(), self.rain.cells());

        match self.front {
            Some(front) => {
                let (width, height) = (self.atlas.cell_width, self.atlas.cell_height);
                for (column, row, count) in self.buffers[front].1.damage(rows, cells) {
                    let (x, y) = (column * width, row * height);
                    surface.damage_buffer(
                        x as i32,
                        y as i32,
                        width.min(self.width - x) as i32,
                        (count * height).min(self.height - y) as i32,
                    );
                }
            }
            None => surface.damage_buffer(0, 0, self.width as i32, self.height as i32),
        }

        let (buffer, shadow) = &mut self.buffers[index];
        if let Some(canvas) = buffer.canvas(&mut self.pool) {
            shadow.paint(canvas, self.width, rows, cells, &self.atlas, palette);
            buffer.attach_to(surface)?;
            self.front = Some(index);
        }
        Ok(())
    }

    /// Reaproveita um buffer já liberado pelo compositor ou cria outro, até o limite.
    fn free_buffer(&mut self) -> Result<Option<usize>, Box<dyn Error>> {
        let free = self.buffers.iter().position(|(b, _)| b.canvas(&mut self.pool).is_some());
        if free.is_some() || self.buffers.len() == MAX_BUFFERS {
            return Ok(free);
        }
        let (width, height) = (self.width as i32, self.height as i32);
        let stride = width * BYTES_PER_PIXEL as i32;
        let (buffer, _) =
            self.pool.create_buffer(width, height, stride, wl_shm::Format::Xrgb8888)?;
        self.buffers.push((buffer, Shadow::unknown(self.rain.cells().len())));
        Ok(Some(self.buffers.len() - 1))
    }
}

/// Converte pixels lógicos em físicos, arredondando como o protocolo exige.
fn physical(logical: u32, scale: u32) -> usize {
    ((logical * scale + SCALE_ONE / 2) / SCALE_ONE).max(1) as usize
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, qh: &QueueHandle<Self>, layer: &LayerSurface) {
        if let Some(index) = self.wallpapers.iter().position(|w| w.layer == *layer) {
            let output = self.wallpapers.remove(index).output.clone();
            // Se o monitor continuar conectado, a superfície volta.
            self.cover(qh, output);
        }
    }

    fn configure(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        layer: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let surface = layer.wl_surface();
        let Some(wallpaper) = self.find(surface) else { return };
        if wallpaper.pending == Pending::Configure {
            wallpaper.pending = Pending::Timer;
        }
        if wallpaper.scene.is_none() || wallpaper.size != configure.new_size {
            wallpaper.size = configure.new_size;
            self.rebuild(qh, surface);
        }
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        let name = self.outputs.info(&output).and_then(|info| info.name);
        if self.config.wants_output(name.as_deref()) {
            self.cover(qh, output);
        }
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn output_destroyed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        output: wl_output::WlOutput,
    ) {
        self.wallpapers.retain(|w| w.output != output);
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        surface: &WlSurface,
        factor: i32,
    ) {
        // Com escala fracionada, o valor exato chega por `preferred_scale`.
        if self.scaling.is_none() {
            self.set_scale(qh, surface, factor.max(1) as u32 * SCALE_ONE);
        }
    }

    fn frame(&mut self, _: &Connection, qh: &QueueHandle<Self>, surface: &WlSurface, _: u32) {
        self.schedule(qh, surface);
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl Dispatch<WpFractionalScaleV1, WlSurface> for App {
    fn event(
        app: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        surface: &WlSurface,
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            app.set_scale(qh, surface, scale);
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState];
}

delegate_compositor!(App);
delegate_layer!(App);
delegate_output!(App);
delegate_registry!(App);
delegate_shm!(App);
delegate_noop!(App: WpFractionalScaleManagerV1);
delegate_noop!(App: CosmicSessionLockLayerManagerV1);
delegate_noop!(App: WpViewporter);
delegate_noop!(App: WpViewport);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_size_follows_the_output_scale() {
        assert_eq!(physical(1440, 120), 1440);
        assert_eq!(physical(1366, 150), 1708);
        assert_eq!(physical(1080, 240), 2160);
        assert_eq!(physical(0, 120), 1);
    }
}
