//! Where ReStudio keeps its files, following the XDG base directories.

use std::env;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Paths {
    pub data: PathBuf,
    pub cache: PathBuf,
    pub config: PathBuf,
}

impl Paths {
    pub fn from_env() -> Self {
        let home = PathBuf::from(env::var_os("HOME").unwrap_or_else(|| "/".into()));
        // The XDG specification says relative values must be ignored.
        let base = |var: &str, fallback: &str| {
            env::var_os(var)
                .map(PathBuf::from)
                .filter(|p| p.is_absolute())
                .unwrap_or_else(|| home.join(fallback))
                .join("restudio")
        };
        Self {
            data: base("XDG_DATA_HOME", ".local/share"),
            cache: base("XDG_CACHE_HOME", ".cache"),
            config: base("XDG_CONFIG_HOME", ".config"),
        }
    }

    pub fn under(root: &Path) -> Self {
        Self {
            data: root.join("data"),
            cache: root.join("cache"),
            config: root.join("config"),
        }
    }

    pub fn builds(&self) -> PathBuf {
        self.data.join("builds")
    }
    pub fn build(&self, guid: &str) -> PathBuf {
        self.builds().join(guid)
    }
    pub fn state(&self) -> PathBuf {
        self.data.join("state.json")
    }
    pub fn lock(&self, name: &str) -> PathBuf {
        self.data.join(format!("{name}.lock"))
    }
    pub fn prefix(&self) -> PathBuf {
        self.data.join("prefix")
    }
    pub fn wine(&self) -> PathBuf {
        self.data.join("wine")
    }
    pub fn dxvk(&self) -> PathBuf {
        self.data.join("dxvk")
    }
    pub fn downloads(&self) -> PathBuf {
        self.cache.join("downloads")
    }
    pub fn log(&self) -> PathBuf {
        self.cache.join("studio.log")
    }
    pub fn config_file(&self) -> PathBuf {
        self.config.join("config.toml")
    }
}
