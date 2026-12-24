mod config;
mod font;
mod rain;
mod render;
mod wayland;

use std::process::ExitCode;

use config::{Config, HELP};

fn main() -> ExitCode {
    let config = match Config::parse(std::env::args().skip(1)) {
        Ok(Some(config)) => config,
        Ok(None) => {
            println!("{HELP}");
            return ExitCode::SUCCESS;
        }
        Err(error) => {
            eprintln!("matrix-wallpaper: {error} (veja --help)");
            return ExitCode::from(2);
        }
    };
    if let Err(error) = wayland::run(config) {
        eprintln!("matrix-wallpaper: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
