use std::{
    fs::{self, File, OpenOptions, TryLockError},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};

use demotool::core::settings::Settings;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "linux")]
mod omarchy;

#[cfg(target_os = "macos")]
use macos as active;
#[cfg(target_os = "linux")]
use omarchy as active;

pub struct InstanceLock {
    _file: File,
}

impl InstanceLock {
    pub fn acquire(path: &Path) -> Result<Option<Self>> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)?;
        match file.try_lock() {
            Ok(()) => Ok(Some(Self { _file: file })),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(error) => Err(error).context("não foi possível bloquear a instância"),
        }
    }
}

#[cfg(unix)]
pub(crate) fn unix_config_path() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|value| Path::new(value).is_absolute())
        .or_else(|| {
            std::env::var_os("HOME").map(|home| Path::new(&home).join(".config").into_os_string())
        })
        .context("diretório de configuração indisponível")?;
    Ok(Path::new(&base).join("demotool/config.toml"))
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn help_text() -> &'static str {
    active::HELP_TEXT
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn help_text() -> &'static str {
    "demotool [--autostart]"
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn config_path() -> Result<PathBuf> {
    active::config_path()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn config_path() -> Result<PathBuf> {
    anyhow::bail!("sistema operacional não suportado")
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn run(settings_path: PathBuf, settings: Settings) -> Result<()> {
    active::run(settings_path, settings)
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
pub fn run(_settings_path: PathBuf, _settings: Settings) -> Result<()> {
    anyhow::bail!("sistema operacional não suportado")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instance_lock_prevents_duplicate_instances_until_dropped() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("nested/demotool.lock");

        let first = InstanceLock::acquire(&path)?;
        assert!(first.is_some());
        assert!(InstanceLock::acquire(&path)?.is_none());

        drop(first);
        assert!(InstanceLock::acquire(&path)?.is_some());
        Ok(())
    }
}
