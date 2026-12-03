//! Noema Deck from the command line: list sessions, edit domains, assign sessions
//! on them, count the tokens used, show what the machine is doing, and serve the
//! map to a browser.
//!
//! The desktop app parses the same [`Cli`] and hands any command to [`run`], so
//! one program is both the window and the command-line tool.

mod cli;
mod commands;
mod find;
mod print;

use std::path::Path;

use anyhow::Result;
use noema_deck_core::{Deck, Map, files::Target};

pub use self::cli::{Cli, Command, DomainCommand};
use self::commands::{domains, monitor, serve, sessions, usage};

/// Carries out one command against the store at `store`, or the per-user one.
pub fn run(store: Option<&Path>, command: Command) -> Result<()> {
    let map = || Map::at(store);
    match command {
        Command::Sessions { unassigned, query } => {
            sessions::list(&map()?, unassigned, query.as_deref())
        }
        Command::Search { text } => sessions::search(&map()?, &text),
        Command::Open { what } => match Target::from_typed(&what, &std::env::current_dir()?) {
            Some(target) => target.show(),
            None => sessions::open(&map()?, &what),
        },
        Command::Rename { session, title } => sessions::rename(&mut map()?, &session, &title),
        Command::Assign { session, domain } => sessions::assign(&mut map()?, &session, &domain),
        Command::Unassign { session, domain } => sessions::unassign(&mut map()?, &session, &domain),
        Command::Usage { limits: true, .. } => usage::limits(),
        Command::Usage { days, .. } => usage::print(days),
        Command::Monitor { processes, host: None } => monitor::print(processes, None),
        Command::Monitor { processes, host: Some(host) } => {
            monitor::print(processes, Some(&map()?.host(&host)?))
        }
        Command::Domain(command) => domains::run(&mut map()?, command),
        Command::Serve { port, ui } => serve::run(Deck::open(store)?, &ui, port),
    }
}
