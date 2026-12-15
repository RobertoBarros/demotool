mod drawing;
#[cfg(target_os = "macos")]
mod macos;
mod paint;
mod settings;
#[cfg(target_os = "linux")]
mod tray;
#[cfg(target_os = "linux")]
mod wayland;

use std::{env, process::ExitCode};

use anyhow::{Result, bail};

use settings::Settings;

#[cfg(target_os = "linux")]
fn run_platform(path: std::path::PathBuf, settings: Settings) -> Result<()> {
    use std::{fs::OpenOptions, path::PathBuf, process::Command as Process};

    use anyhow::Context;
    use calloop::{EventLoop, channel};
    use calloop_wayland_source::WaylandSource;
    use ksni::blocking::TrayMethods;
    use wayland_client::Connection;

    use tray::{Command, DemoTray};

    let runtime =
        PathBuf::from(env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR indisponível")?);
    let display =
        PathBuf::from(env::var_os("WAYLAND_DISPLAY").context("WAYLAND_DISPLAY indisponível")?);
    let lock_name = format!(
        "demotool-{}.lock",
        display
            .file_name()
            .context("WAYLAND_DISPLAY inválido")?
            .to_string_lossy()
    );
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(runtime.join(lock_name))?;
    match lock.try_lock() {
        Ok(()) => (),
        Err(std::fs::TryLockError::WouldBlock) => return Ok(()),
        Err(error) => return Err(error).context("não foi possível bloquear a instância"),
    }

    let connection = Connection::connect_to_env().context("conexão Wayland indisponível")?;
    let (mut app, queue) = wayland::App::connect(&connection, settings)?;
    let qh = queue.handle();
    let (sender, receiver) = channel::channel();
    let tray = DemoTray::new(settings, sender)
        .spawn()
        .context("bandeja do Omarchy indisponível")?;

    let mut event_loop: EventLoop<wayland::App> = EventLoop::try_new()?;
    WaylandSource::new(connection, queue).insert(event_loop.handle())?;
    let menu = tray.clone();
    let result = event_loop
        .handle()
        .insert_source(receiver, move |event, _, app| {
            let mut settings = app.settings;
            match event {
                channel::Event::Msg(Command::Color(color)) => settings.brush.color = color,
                channel::Event::Msg(Command::BrushSize(size)) => settings.brush.size = size,
                channel::Event::Msg(Command::Autostart) => settings.autostart = !settings.autostart,
                channel::Event::Msg(Command::Quit) | channel::Event::Closed => {
                    app.exit = true;
                    return;
                }
            }
            match settings.save(&path) {
                Ok(()) => {
                    app.apply_settings(settings);
                    menu.update(|tray| tray.apply_settings(settings));
                }
                Err(error) => {
                    let message = format!("Não foi possível salvar as preferências. {error:#}");
                    eprintln!("demotool: {message}");
                    std::thread::spawn(move || {
                        let _ = Process::new("notify-send")
                            .args(["demotool", &message])
                            .status();
                    });
                }
            }
        });
    // The insertion error owns the source, which is not Sync and cannot be put in anyhow.
    result.map_err(|e| anyhow::anyhow!("menu da bandeja: {}", e.error))?;

    while !app.exit {
        event_loop.dispatch(app.dispatch_timeout(), &mut app)?;
        if !app.exit {
            app.update(&qh)?;
        }
    }
    drop(app);
    tray.shutdown().wait();
    Ok(())
}

#[cfg(target_os = "macos")]
fn run_platform(path: std::path::PathBuf, settings: Settings) -> Result<()> {
    macos::run(path, settings)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn run_platform(_path: std::path::PathBuf, _settings: Settings) -> Result<()> {
    bail!("sistema operacional não suportado")
}

fn run() -> Result<()> {
    let auto = match env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [arg] if arg == "--autostart" => true,
        [arg] if arg == "--help" || arg == "-h" => {
            #[cfg(target_os = "macos")]
            println!(
                "demotool [--autostart]\n\nSegure Ctrl + S para apontar e arraste com o botão esquerdo para desenhar.\nToque Ctrl + X para desfazer. Segure por meio segundo para apagar tudo."
            );
            #[cfg(not(target_os = "macos"))]
            println!(
                "demotool [--autostart]\n\nSegure Option esquerdo + Q para apontar e arraste com o botão esquerdo para desenhar.\nToque Option esquerdo + ` (à esquerda do 1) para desfazer. Segure por meio segundo para apagar tudo."
            );
            return Ok(());
        }
        [arg] if arg == "--version" => {
            println!("demotool {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        _ => bail!("argumento inválido. Consulte demotool --help"),
    };
    let path = Settings::path()?;
    let settings = Settings::load(&path)?;
    if auto && !settings.autostart {
        return Ok(());
    }

    run_platform(path, settings)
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
