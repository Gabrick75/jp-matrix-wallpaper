//! Localização da fonte e rasterização dos glifos.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

use ab_glyph::{Font, FontVec, PxScale, ScaleFont, point};

/// Tamanho da célula em relação ao corpo da fonte.
const CELL_WIDTH: f32 = 0.85;
const CELL_HEIGHT: f32 = 1.05;
/// Distância da linha de base ao centro vertical de um caractere japonês.
const CENTER_ABOVE_BASELINE: f32 = 0.38;

pub struct FontSource {
    path: PathBuf,
    index: u32,
}

impl FontSource {
    pub fn locate(path: Option<&Path>) -> Result<Self, String> {
        if let Some(path) = path {
            return Ok(Self { path: path.to_owned(), index: 0 });
        }
        let output = Command::new("fc-match")
            .args(["-f", "%{index}\n%{file}", "Noto Sans CJK JP"])
            .output()
            .map_err(|e| format!("não foi possível executar fc-match: {e}"))?;
        let text = String::from_utf8_lossy(&output.stdout);
        text.split_once('\n')
            .and_then(|(index, path)| Some(Self { index: index.parse().ok()?, path: path.into() }))
            .ok_or_else(|| "fc-match não encontrou nenhuma fonte; use --font".to_owned())
    }

    /// Lê o arquivo sob demanda: a fonte tem dezenas de MB e só é usada ao criar um atlas.
    fn load(&self) -> Result<FontVec, String> {
        let path = self.path.display();
        let data = fs::read(&self.path).map_err(|e| format!("{path}: {e}"))?;
        FontVec::try_from_vec_and_index(data, self.index).map_err(|e| format!("{path}: {e}"))
    }
}

/// Todos os glifos rasterizados em um tamanho, como máscaras de opacidade.
pub struct Atlas {
    pub cell_width: usize,
    pub cell_height: usize,
    pub glyphs: u8,
    coverage: Vec<u8>,
}

impl Atlas {
    /// `size` é o corpo da fonte em pixels físicos.
    pub fn new(source: &FontSource, size: f32) -> Result<Self, String> {
        let font = source.load()?;
        let units = font.units_per_em().ok_or("fonte sem units_per_em")?;
        let scale = PxScale::from(size * font.height_unscaled() / units);
        let scaled = font.as_scaled(scale);

        let cell_width = (size * CELL_WIDTH).round().max(1.0) as usize;
        let cell_height = (size * CELL_HEIGHT).round().max(1.0) as usize;
        let baseline = cell_height as f32 / 2.0 + size * CENTER_ABOVE_BASELINE;

        let mut coverage = Vec::new();
        let mut glyphs = 0;
        for id in characters().map(|c| font.glyph_id(c)).filter(|id| id.0 != 0) {
            let left = (cell_width as f32 - scaled.h_advance(id)) / 2.0;
            let glyph = id.with_scale_and_position(scale, point(left, baseline));
            let Some(outline) = font.outline_glyph(glyph) else {
                continue;
            };
            let start = coverage.len();
            coverage.resize(start + cell_width * cell_height, 0);
            let mask = &mut coverage[start..];
            let origin = outline.px_bounds().min;
            outline.draw(|x, y, alpha| {
                let (x, y) = (origin.x as i32 + x as i32, origin.y as i32 + y as i32);
                if (0..cell_width as i32).contains(&x) && (0..cell_height as i32).contains(&y) {
                    mask[y as usize * cell_width + x as usize] = (alpha * 255.0).round() as u8;
                }
            });
            glyphs += 1;
        }
        if glyphs == 0 {
            return Err(format!("{}: fonte sem katakana nem dígitos", source.path.display()));
        }
        Ok(Self { cell_width, cell_height, glyphs, coverage })
    }

    pub fn glyph(&self, index: u8) -> &[u8] {
        let len = self.cell_width * self.cell_height;
        &self.coverage[usize::from(index) * len..][..len]
    }

    #[cfg(test)]
    pub fn solid(cell_width: usize, cell_height: usize, glyphs: u8) -> Self {
        let coverage = vec![255; cell_width * cell_height * usize::from(glyphs)];
        Self { cell_width, cell_height, glyphs, coverage }
    }
}

/// Katakana de meia largura, katakana comum e dígitos (menos de 256 no total).
fn characters() -> impl Iterator<Item = char> {
    ('\u{FF66}'..='\u{FF9D}').chain('ァ'..='ン').chain('0'..='9')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glyph_indices_fit_in_a_byte() {
        assert!(characters().count() < 256);
    }

    #[test]
    fn missing_font_is_reported() {
        let source = FontSource::locate(Some(Path::new("/nao/existe.ttc"))).unwrap();
        assert!(Atlas::new(&source, 18.0).is_err());
    }
}
