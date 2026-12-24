//! Opções de linha de comando.

use std::{fmt::Display, ops::RangeInclusive, path::PathBuf, str::FromStr};

pub const HELP: &str = "\
Chuva de caracteres japoneses como papel de parede (wlr-layer-shell)

Uso: matrix-wallpaper [OPÇÕES]

  --fps <N>          quadros por segundo, 1 a 240 (padrão: 24)
  --font-size <PX>   tamanho da fonte em pixels lógicos, 6 a 200 (padrão: 18)
  --color <HEX>      cor dos caracteres, RRGGBB (padrão: ffffff)
  --density <D>      fração das colunas ativas, 0.01 a 1 (padrão: 0.9)
  --font <ARQUIVO>   fonte TTF/OTF/TTC (padrão: Noto Sans CJK via fc-match)
  --outputs <LISTA>  monitores separados por vírgula (padrão: todos)
  -h, --help         mostra esta ajuda";

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub fps: u32,
    pub font_size: f32,
    pub color: [u8; 3],
    pub density: f32,
    pub font: Option<PathBuf>,
    /// Vazio significa todos os monitores.
    pub outputs: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            fps: 24,
            font_size: 18.0,
            color: [0xff; 3],
            density: 0.9,
            font: None,
            outputs: Vec::new(),
        }
    }
}

impl Config {
    /// Interpreta os argumentos; `None` significa que a ajuda foi pedida.
    pub fn parse(args: impl IntoIterator<Item = String>) -> Result<Option<Self>, String> {
        let mut config = Self::default();
        let mut args = args.into_iter();

        while let Some(arg) = args.next() {
            if arg == "-h" || arg == "--help" {
                return Ok(None);
            }
            let (name, inline) = match arg.split_once('=') {
                Some((name, value)) => (name, Some(value.to_owned())),
                None => (arg.as_str(), None),
            };
            let mut value = || {
                inline
                    .clone()
                    .or_else(|| args.next())
                    .ok_or_else(|| format!("falta o valor de {name}"))
            };
            match name {
                "--fps" => config.fps = number(name, &value()?, 1..=240)?,
                "--font-size" => config.font_size = number(name, &value()?, 6.0..=200.0)?,
                "--density" => config.density = number(name, &value()?, 0.01..=1.0)?,
                "--color" => config.color = color(&value()?)?,
                "--font" => config.font = Some(value()?.into()),
                "--outputs" => config.outputs = list(&value()?),
                _ => return Err(format!("opção desconhecida: {arg}")),
            }
        }
        Ok(Some(config))
    }

    pub fn wants_output(&self, name: Option<&str>) -> bool {
        self.outputs.is_empty() || name.is_some_and(|name| self.outputs.iter().any(|o| o == name))
    }
}

fn number<T>(name: &str, text: &str, range: RangeInclusive<T>) -> Result<T, String>
where
    T: FromStr + PartialOrd + Display,
{
    text.parse()
        .ok()
        .filter(|value| range.contains(value))
        .ok_or_else(|| {
            let (min, max) = (range.start(), range.end());
            format!("{name}: use um número de {min} a {max}, não \"{text}\"")
        })
}

fn color(text: &str) -> Result<[u8; 3], String> {
    let hex = text.strip_prefix('#').unwrap_or(text);
    let valid = hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit());
    match u32::from_str_radix(hex, 16) {
        Ok(rgb) if valid => Ok([(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8]),
        _ => Err(format!("--color: use RRGGBB, não \"{text}\"")),
    }
}

fn list(text: &str) -> Vec<String> {
    text.split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Option<Config>, String> {
        Config::parse(line.split_whitespace().map(str::to_owned))
    }

    #[test]
    fn defaults_are_white_on_every_output() {
        let config = parse("").unwrap().unwrap();
        assert_eq!(config, Config::default());
        assert_eq!(config.color, [255; 3]);
        assert!(config.wants_output(Some("eDP-1")) && config.wants_output(None));
    }

    #[test]
    fn reads_both_value_styles() {
        let config = parse("--fps 30 --color=#0080ff --outputs eDP-1,HDMI-A-1 --font=/a.ttc");
        let config = config.unwrap().unwrap();
        assert_eq!(config.fps, 30);
        assert_eq!(config.color, [0, 0x80, 0xff]);
        assert_eq!(config.font, Some("/a.ttc".into()));
        assert!(config.wants_output(Some("HDMI-A-1")));
        assert!(!config.wants_output(Some("DP-1")) && !config.wants_output(None));
    }

    #[test]
    fn rejects_invalid_input() {
        for line in [
            "--fps 0",
            "--fps",
            "--density NaN",
            "--density 2",
            "--color fff",
            "--color +12345",
            "--font-size x",
            "--nope",
            "sobra",
        ] {
            assert!(parse(line).is_err(), "{line}");
        }
    }

    #[test]
    fn help_wins() {
        assert_eq!(parse("--fps 30 --help"), Ok(None));
    }
}
