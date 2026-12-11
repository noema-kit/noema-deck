//! ADE's own records, kept in one `SQLite` file: domains, the links between
//! them, which sessions belong to which domains, and a few settings.

mod assignments;
mod domains;
mod schema;
mod settings;

pub use self::settings::{
    Appearance, Direction, KeptSession, Layout, Mode, OpenPane, OpenPanes, Profile, Shortcuts,
};

use std::{
    env, fs,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};
use rusqlite::Connection;

use crate::model::folder;

pub struct Store {
    connection: Connection,
}

impl Store {
    /// Opens the store at `path`, creating it on first use and bringing an
    /// older one up to date.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).with_context(|| format!("Create {}", parent.display()))?;
        }
        let connection =
            Connection::open(path).with_context(|| format!("Open {}", path.display()))?;
        Self::prepare(connection)
    }

    fn prepare(connection: Connection) -> Result<Self> {
        connection.execute_batch("PRAGMA foreign_keys = ON")?;
        schema::migrate(&connection)?;
        Ok(Self { connection })
    }

    #[cfg(test)]
    pub(crate) fn in_memory() -> Result<Self> {
        Self::prepare(Connection::open_in_memory()?)
    }
}

/// The store at `store`, else the per-user one.
pub fn path(store: Option<&Path>) -> Result<PathBuf> {
    store.map_or_else(default_path, |store| Ok(store.to_owned()))
}

/// The per-user store: `$NOEMA_ADE_STORE` when set, else
/// `~/Library/Application Support/noema-deck/deck.db` on macOS and
/// `$XDG_DATA_HOME/noema-deck/deck.db` elsewhere. The folder keeps the earlier
/// name, Noema Deck, so an existing store carries over.
fn default_path() -> Result<PathBuf> {
    if let Some(path) = env::var_os("NOEMA_ADE_STORE").filter(|value| !value.is_empty()) {
        return Ok(path.into());
    }
    let data = if cfg!(target_os = "macos") {
        env::home_dir().context("No home directory")?.join("Library/Application Support")
    } else {
        folder::from_env("XDG_DATA_HOME", ".local/share")?
    };
    Ok(data.join("noema-deck/deck.db"))
}
