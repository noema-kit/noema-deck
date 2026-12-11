//! `noema-ade-cli`: Noema ADE without the window.

use anyhow::Result;
use clap::{CommandFactory, Parser};
use noema_ade_cli::Cli;

fn main() -> Result<()> {
    // ADE starts this program again to keep each pane.
    noema_ade_core::pane::keep_if_asked();
    // And `ssh` starts it to ask for a host's password.
    noema_ade_core::host::answer_if_asked();
    let cli = Cli::parse();
    match cli.command {
        Some(command) => noema_ade_cli::run(cli.store.as_deref(), command),
        None => Ok(Cli::command().print_help()?),
    }
}
