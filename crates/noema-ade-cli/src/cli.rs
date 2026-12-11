//! The commands and their arguments.

use std::path::PathBuf;

use clap::{Parser, Subcommand};
use noema_ade_core::map::import;

#[derive(Parser)]
#[command(
    name = "noema-ade",
    version,
    about = "The agent-centric development environment: Claude Code, Codex and Antigravity sessions by domain"
)]
pub struct Cli {
    /// Store file. Defaults to the per-user application data directory.
    #[arg(long, global = true, value_name = "PATH")]
    pub store: Option<PathBuf>,
    #[command(subcommand)]
    pub command: Option<Command>,
}

#[derive(Subcommand)]
pub enum Command {
    /// List sessions, most recent first.
    Sessions {
        /// Only sessions assigned to no domain.
        #[arg(long)]
        unassigned: bool,
        /// Only sessions whose title or folder contains this text.
        #[arg(long, value_name = "TEXT")]
        query: Option<String>,
    },
    /// Find the sessions in which a phrase was said, by you or the agent.
    Search {
        /// The phrase, in any case.
        text: String,
    },
    /// Open a session in its agent, or show a file or folder in ADE's window.
    Open {
        /// A session's ID or the start of it, or a path, maybe followed by a
        /// line and a column, as `src/main.rs:12:5`.
        what: String,
    },
    /// Name a session where its agent keeps names.
    Rename {
        /// The session's ID, or the start of it.
        session: String,
        title: String,
    },
    /// Assign a session to a domain.
    Assign {
        /// The session's ID, or the start of it.
        session: String,
        /// The domain's ID or name.
        domain: String,
    },
    /// Remove a session from a domain.
    Unassign {
        /// The session's ID, or the start of it.
        session: String,
        /// The domain's ID or name.
        domain: String,
    },
    /// Show the tokens each agent used, by model.
    Usage {
        /// How many days to count, today included.
        #[arg(long, default_value_t = 7)]
        days: u64,
        /// Ask each agent how much of its plan is used instead.
        #[arg(long)]
        limits: bool,
    },
    /// Show what the machine is doing, and its busiest processes.
    Monitor {
        /// How many processes to list.
        #[arg(long, default_value_t = 10)]
        processes: usize,
        /// A host to read over SSH instead: one ADE knows by name, or an address.
        #[arg(long)]
        host: Option<String>,
    },
    /// Edit and inspect domains.
    #[command(subcommand)]
    Domain(DomainCommand),
    /// Serve the interface to a browser on this machine.
    Serve {
        /// Port to listen on, or 0 for any free one.
        #[arg(long, default_value_t = 4270)]
        port: u16,
        /// Folder holding the interface files.
        #[arg(long, default_value = "ui/dist", value_name = "DIR")]
        ui: PathBuf,
    },
}

#[derive(Subcommand)]
pub enum DomainCommand {
    /// Show the domain tree with session counts.
    List,
    /// Add a root domain, or a subdomain under another.
    Add {
        name: String,
        /// The parent domain.
        #[arg(long, value_name = "DOMAIN")]
        under: Option<String>,
    },
    /// Add a folder, and the folders inside it, as a tree of domains.
    Import {
        /// The folder whose own domain heads the tree.
        folder: PathBuf,
        /// The parent domain.
        #[arg(long, value_name = "DOMAIN")]
        under: Option<String>,
        /// How many levels of folders inside it to add.
        #[arg(long, default_value_t = import::DEPTH)]
        depth: usize,
    },
    /// Rename a domain.
    Rename { domain: String, name: String },
    /// Delete a domain. Its sessions stay with their agents.
    Delete { domain: String },
    /// Make one domain a subdomain of another.
    Link { parent: String, child: String },
    /// Remove the link between a parent and a subdomain.
    Unlink { parent: String, child: String },
    /// List the sessions in a domain.
    Show {
        domain: String,
        /// Include the subdomains.
        #[arg(long)]
        all: bool,
    },
}
