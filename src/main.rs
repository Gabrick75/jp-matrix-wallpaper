mod config;
mod font;
mod rain;
mod render;

use std::process::ExitCode;

use config::{Config, HELP};

fn main() -> ExitCode {
    match Config::parse(std::env::args().skip(1)) {
        Ok(Some(config)) => println!("{config:?}"),
        Ok(None) => println!("{HELP}"),
        Err(error) => {
            eprintln!("matrix-wallpaper: {error} (veja --help)");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}
