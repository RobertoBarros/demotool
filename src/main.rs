mod platform;

use std::{env, process::ExitCode};

use anyhow::{Result, bail};

use demotool::core::settings::Settings;

fn run() -> Result<()> {
    let auto = match env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [arg] if arg == "--autostart" => true,
        [arg] if arg == "--help" || arg == "-h" => {
            println!("{}", platform::help_text());
            return Ok(());
        }
        [arg] if arg == "--version" => {
            println!("demotool {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => bail!("argumento inválido. Consulte demotool --help"),
    };
    let path = platform::config_path()?;
    let settings = Settings::load(&path)?;
    if auto && !settings.autostart {
        return Ok(());
    }

    platform::run(path, settings)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("demotool: {error:#}");
            ExitCode::FAILURE
        }
    }
}
