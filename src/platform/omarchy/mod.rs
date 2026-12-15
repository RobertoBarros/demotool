mod tray;
mod wayland;

use std::{env, path::PathBuf, process::Command as Process};

use anyhow::{Context, Result};
use calloop::{EventLoop, channel};
use calloop_wayland_source::WaylandSource;
use ksni::blocking::TrayMethods;
use wayland_client::Connection;

use demotool::core::{
    app::{MenuCommand, MenuResult},
    settings::Settings,
};

use crate::platform::{InstanceLock, unix_config_path};

use self::tray::DemoTray;

pub const HELP_TEXT: &str = "demotool [--autostart]\n\nSegure Option esquerdo + Q para apontar e arraste com o botão esquerdo para desenhar.\nToque Option esquerdo + ` (à esquerda do 1) para desfazer. Segure por meio segundo para apagar tudo.";

pub fn config_path() -> Result<PathBuf> {
    unix_config_path()
}

fn lock_path() -> Result<PathBuf> {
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
    Ok(runtime.join(lock_name))
}

fn notify_error(message: String) {
    std::thread::spawn(move || {
        let _ = Process::new("notify-send")
            .args(["demotool", &message])
            .status();
    });
}

pub fn run(settings_path: PathBuf, settings: Settings) -> Result<()> {
    let Some(_lock) = InstanceLock::acquire(&lock_path()?)? else {
        return Ok(());
    };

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
            let command = match event {
                channel::Event::Msg(command) => command,
                channel::Event::Closed => MenuCommand::Quit,
            };
            match app.handle_menu_command(command, &settings_path) {
                MenuResult::Updated { settings, .. } => {
                    menu.update(|tray| tray.apply_settings(settings));
                }
                MenuResult::SaveFailed(message) => {
                    eprintln!("demotool: {message}");
                    notify_error(message);
                }
                MenuResult::Quit => {}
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
