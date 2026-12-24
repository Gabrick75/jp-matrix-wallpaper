//! Simulação da chuva em uma grade de células, sem depender de Wayland ou pixels.

use fastrand::Rng;

/// Maior intensidade de uma célula; 0 é o fundo.
pub const MAX_LEVEL: u8 = 15;

/// Linhas por segundo.
const SPEED: (f32, f32) = (5.0, 18.0);
/// Comprimento do rastro em relação à altura da tela.
const TRAIL: (f32, f32) = (0.2, 0.8);
/// Trocas por segundo de cada caractere visível.
const MUTATION_RATE: f32 = 0.25;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Cell {
    pub glyph: u8,
    pub level: u8,
}

struct Column {
    /// Linha da cabeça; negativa enquanto a coluna espera para entrar na tela.
    head: f32,
    speed: f32,
    trail: usize,
}

pub struct Rain {
    rows: usize,
    glyphs: u8,
    density: f32,
    columns: Vec<Column>,
    /// Células por coluna: a linha `r` da coluna `c` fica em `c * rows + r`.
    cells: Vec<Cell>,
    rng: Rng,
}

impl Rain {
    pub fn new(columns: usize, rows: usize, glyphs: u8, density: f32, mut rng: Rng) -> Self {
        let columns = (0..columns)
            .map(|_| {
                let mut column = Column::random(rows, density, &mut rng);
                // Espalha as entradas para a tela não começar com uma linha única.
                column.head -= rng.f32() * rows as f32;
                column
            })
            .collect::<Vec<_>>();
        let cells = vec![Cell::default(); columns.len() * rows];
        Self { rows, glyphs, density, columns, cells, rng }
    }

    pub fn rows(&self) -> usize {
        self.rows
    }

    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }

    /// Avança a simulação em `dt` segundos.
    pub fn advance(&mut self, dt: f32) {
        let Self { rows, glyphs, density, columns, cells, rng } = self;
        for (column, cells) in columns.iter_mut().zip(cells.chunks_exact_mut(*rows)) {
            let before = column.head.floor() as i32;
            column.head += column.speed * dt;
            let head = column.head.floor() as i32;

            if head != before {
                if head >= (*rows + column.trail) as i32 {
                    cells.fill(Cell::default());
                    *column = Column::random(*rows, *density, rng);
                    continue;
                }
                for (row, cell) in cells.iter_mut().enumerate() {
                    let row = row as i32;
                    if row > before && row <= head {
                        cell.glyph = rng.u8(..*glyphs);
                    }
                    cell.level = column.level(head - row);
                    if cell.level == 0 {
                        *cell = Cell::default();
                    }
                }
            }

            if rng.f32() < MUTATION_RATE * column.trail as f32 * dt {
                let row = head - rng.usize(..column.trail) as i32;
                if let Some(cell) = usize::try_from(row).ok().and_then(|row| cells.get_mut(row)) {
                    cell.glyph = rng.u8(..*glyphs);
                }
            }
        }
    }
}

impl Column {
    fn random(rows: usize, density: f32, rng: &mut Rng) -> Self {
        let mut between = |(min, max): (f32, f32)| min + rng.f32() * (max - min);
        let height = rows as f32;
        let trail = (height * between(TRAIL)).max(2.0);
        // A espera média faz a coluna ficar ativa em uma fração `density` do tempo.
        let wait = (height + trail) * (1.0 - density) / density * between((0.0, 2.0));
        Self { head: -1.0 - wait, speed: between(SPEED), trail: trail as usize }
    }

    /// Intensidade a `distance` linhas acima da cabeça.
    fn level(&self, distance: i32) -> u8 {
        match usize::try_from(distance) {
            Ok(distance) if distance < self.trail => {
                MAX_LEVEL - (distance * usize::from(MAX_LEVEL) / self.trail) as u8
            }
            _ => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rain(density: f32) -> Rain {
        Rain::new(60, 40, 100, density, Rng::with_seed(7))
    }

    fn lit(rain: &Rain) -> usize {
        rain.cells().iter().filter(|cell| cell.level > 0).count()
    }

    #[test]
    fn trail_fades_from_head_to_background() {
        let column = Column { head: 0.0, speed: 1.0, trail: 20 };
        let levels: Vec<_> = (-1..=20).map(|d| column.level(d)).collect();
        assert_eq!((levels[0], levels[1], levels[21]), (0, MAX_LEVEL, 0));
        assert!(levels[1..].is_sorted_by(|a, b| a >= b));
        assert!(levels[1..21].iter().all(|&level| level > 0));
    }

    #[test]
    fn cells_stay_valid_even_with_long_steps() {
        let mut rain = rain(0.9);
        for step in 0..5000 {
            rain.advance(if step % 7 == 0 { 0.5 } else { 0.04 });
            for cell in rain.cells() {
                assert!(cell.glyph < 100 && cell.level <= MAX_LEVEL);
                assert!(cell.level > 0 || *cell == Cell::default());
            }
        }
    }

    #[test]
    fn density_controls_how_much_is_lit() {
        let average = |density| {
            let mut rain = rain(density);
            (0..10_000)
                .map(|_| {
                    rain.advance(0.04);
                    lit(&rain)
                })
                .sum::<usize>()
                / 10_000
        };
        let (low, high) = (average(0.2), average(1.0));
        assert!(low > 0 && low * 3 < high, "{low} {high}");
    }
}
