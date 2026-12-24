//! Desenho das células em um buffer XRGB8888.

use crate::{
    font::{Atlas, Bounds},
    rain::{Cell, MAX_LEVEL},
};

pub const BYTES_PER_PIXEL: usize = 4;

/// Cores prontas para cada combinação de intensidade e opacidade, sobre fundo preto.
pub struct Palette(Vec<[[u8; BYTES_PER_PIXEL]; 256]>);

impl Palette {
    pub fn new(color: [u8; 3]) -> Self {
        let max = u32::from(MAX_LEVEL) * 255;
        let shade = |level: u8, alpha: usize| {
            let [r, g, b] = color
                .map(|channel| (u32::from(channel) * u32::from(level) * alpha as u32 / max) as u8);
            u32::from_be_bytes([0xff, r, g, b]).to_ne_bytes()
        };
        Self(
            (0..=MAX_LEVEL).map(|level| std::array::from_fn(|alpha| shade(level, alpha))).collect(),
        )
    }
}

/// Conteúdo de um buffer, para redesenhar apenas o que mudou desde o último uso dele.
pub struct Shadow(Vec<Option<Cell>>);

impl Shadow {
    /// Estado de um buffer recém-criado, cujo conteúdo é desconhecido.
    pub fn unknown(cells: usize) -> Self {
        Self(vec![None; cells])
    }

    /// Desenha em `canvas` as células diferentes das que o buffer já contém.
    pub fn paint(
        &mut self,
        canvas: &mut [u8],
        width: usize,
        rows: usize,
        cells: &[Cell],
        atlas: &Atlas,
        palette: &Palette,
    ) {
        // Linha a linha, para tocar menos páginas de memória do que coluna a coluna.
        for index in (0..rows).flat_map(|row| (row..cells.len()).step_by(rows)) {
            let (shown, cell) = (&mut self.0[index], cells[index]);
            if *shown == Some(cell) {
                continue;
            }
            // Fora dos limites do glifo antigo e do novo, a célula já está preta.
            let area = match *shown {
                Some(old) => atlas.bounds(old.glyph).union(atlas.bounds(cell.glyph)),
                None => atlas.cell(),
            };
            *shown = Some(cell);
            let origin = (index / rows * atlas.cell_width, index % rows * atlas.cell_height);
            blit(canvas, width, origin, area, cell, atlas, palette);
        }
    }

    /// Faixas `(coluna, primeira linha, linhas)` em que as células diferem deste conteúdo.
    pub fn damage(
        &self,
        rows: usize,
        cells: &[Cell],
    ) -> impl Iterator<Item = (usize, usize, usize)> {
        let columns = self.0.chunks_exact(rows).zip(cells.chunks_exact(rows));
        columns.enumerate().filter_map(|(column, (shown, cells))| {
            let changed = |(shown, cell): (&Option<Cell>, &Cell)| *shown != Some(*cell);
            let first = shown.iter().zip(cells).position(changed)?;
            let last = shown.iter().zip(cells).rposition(changed)?;
            Some((column, first, last - first + 1))
        })
    }
}

/// Copia a parte `area` de um glifo, cortando o que passar das bordas direita e inferior.
fn blit(
    canvas: &mut [u8],
    width: usize,
    origin: (usize, usize),
    area: Bounds,
    cell: Cell,
    atlas: &Atlas,
    palette: &Palette,
) {
    let colors = &palette.0[usize::from(cell.level)];
    let (left, right) = (origin.0 + area.left, (origin.0 + area.right).min(width));
    if left >= right {
        return;
    }
    let lines = canvas.chunks_exact_mut(width * BYTES_PER_PIXEL).skip(origin.1 + area.top);
    let masks = atlas.glyph(cell.glyph).chunks_exact(atlas.cell_width);
    for (line, mask) in lines.zip(masks.take(area.bottom).skip(area.top)) {
        let (pixels, _) = line.as_chunks_mut::<BYTES_PER_PIXEL>();
        for (pixel, &alpha) in pixels[left..right].iter_mut().zip(&mask[area.left..]) {
            *pixel = colors[usize::from(alpha)];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIT: Cell = Cell { glyph: 1, level: MAX_LEVEL };
    const DARK: Cell = Cell { glyph: 0, level: 0 };

    #[test]
    fn white_palette_only_produces_neutral_shades() {
        let palette = Palette::new([255; 3]);
        for &color in palette.0.iter().flatten() {
            let [_, r, g, b] = u32::from_ne_bytes(color).to_be_bytes();
            assert!(r == g && g == b);
        }
        assert_eq!(u32::from_ne_bytes(palette.0[usize::from(MAX_LEVEL)][255]), 0xffff_ffff);
        assert_eq!(u32::from_ne_bytes(palette.0[0][255]), 0xff00_0000);
    }

    #[test]
    fn paints_clipped_cells() {
        // Grade 2x2 de células 4x4 em uma tela 6x5.
        let mut canvas = vec![0; 6 * 5 * BYTES_PER_PIXEL];
        let mut shadow = Shadow::unknown(4);
        let (atlas, palette) = (Atlas::solid(4, 4, 2), Palette::new([255; 3]));
        shadow.paint(&mut canvas, 6, 2, &[DARK, DARK, DARK, LIT], &atlas, &palette);
        let (pixels, _) = canvas.as_chunks::<BYTES_PER_PIXEL>();
        for (i, &pixel) in pixels.iter().enumerate() {
            let lit = i % 6 >= 4 && i / 6 >= 4;
            let expected = if lit { 0xffff_ffff } else { 0xff00_0000 };
            assert_eq!(u32::from_ne_bytes(pixel), expected, "pixel {i}");
        }
    }

    #[test]
    fn partial_repaint_matches_a_full_one() {
        let source = crate::font::FontSource::locate(None).unwrap();
        let (atlas, palette) = (Atlas::new(&source, 18.0).unwrap(), Palette::new([255; 3]));
        let (width, height) = (200_usize, 150_usize);
        let (columns, rows) =
            (width.div_ceil(atlas.cell_width), height.div_ceil(atlas.cell_height));
        let mut rain =
            crate::rain::Rain::new(columns, rows, atlas.glyphs(), 1.0, fastrand::Rng::with_seed(3));

        let mut reused = vec![0; width * height * BYTES_PER_PIXEL];
        let mut shadow = Shadow::unknown(columns * rows);
        for _ in 0..500 {
            rain.advance(0.04);
            shadow.paint(&mut reused, width, rows, rain.cells(), &atlas, &palette);
            let mut fresh = vec![0; reused.len()];
            Shadow::unknown(columns * rows).paint(
                &mut fresh,
                width,
                rows,
                rain.cells(),
                &atlas,
                &palette,
            );
            assert!(reused == fresh);
        }
    }

    #[test]
    fn damage_covers_changes_per_column() {
        let mut shadow = Shadow::unknown(6);
        assert_eq!(shadow.damage(3, &[DARK; 6]).count(), 2);
        shadow.0.fill(Some(DARK));
        assert_eq!(shadow.damage(3, &[DARK; 6]).count(), 0);
        let next = [DARK, DARK, DARK, DARK, LIT, LIT];
        assert_eq!(shadow.damage(3, &next).collect::<Vec<_>>(), [(1, 1, 2)]);
    }
}
