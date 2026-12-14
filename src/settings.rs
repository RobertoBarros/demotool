use std::{
    fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::drawing::Color;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(default)]
pub struct Settings {
    pub color: Color,
    pub autostart: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            color: Color::Orange,
            autostart: true,
        }
    }
}

impl Settings {
    pub fn path() -> Result<PathBuf> {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|value| Path::new(value).is_absolute())
            .or_else(|| {
                std::env::var_os("HOME")
                    .map(|home| Path::new(&home).join(".config").into_os_string())
            })
            .context("diretório de configuração indisponível")?;
        Ok(Path::new(&base).join("demotool/config.toml"))
    }

    pub fn load(path: &Path) -> Result<Self> {
        match fs::read_to_string(path) {
            Ok(text) => toml::from_str(&text)
                .with_context(|| format!("configuração inválida em {}", path.display())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => {
                Err(error).with_context(|| format!("não foi possível ler {}", path.display()))
            }
        }
    }

    pub fn save(self, path: &Path) -> Result<()> {
        let dir = path
            .parent()
            .context("diretório de configuração indisponível")?;
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(toml::to_string(&self)?.as_bytes())?;
        file.as_file().sync_all()?;
        file.persist(path)
            .with_context(|| format!("não foi possível salvar {}", path.display()))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preferences_use_defaults_and_persist_both_values() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("demotool/config.toml");
        assert_eq!(
            Settings::load(&path)?,
            Settings {
                color: Color::Orange,
                autostart: true
            }
        );
        let settings = Settings {
            color: Color::Cyan,
            autostart: false,
        };
        settings.save(&path)?;
        assert_eq!(Settings::load(&path)?, settings);
        fs::write(&path, "color = \"blue\"")?;
        assert_eq!(
            Settings::load(&path)?,
            Settings {
                color: Color::Blue,
                autostart: true
            }
        );
        Ok(())
    }
}
