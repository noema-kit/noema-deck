//! The core of Noema Deck: agent sessions arranged on a map of domains.
//!
//! Sessions stay with the agent that created them. Deck keeps the domains, the
//! links between them and which sessions belong to which domains, and runs an
//! agent's own interface in shell panes.
//!
//! | Module | Holds |
//! | --- | --- |
//! | [`agent`] | The agents, each a type that does what Deck asks of it, by one interface |
//! | [`session`], [`domain`] | The things on the map |
//! | [`store`] | Deck's own records, in one `SQLite` file |
//! | [`map`] | The map as a whole, and the requests that change it |
//! | [`pane`] | Shell panes on pseudoterminals |
//! | [`chat`] | A session as a chat: the events an agent's records and frames are read into |
//! | [`usage`] | The tokens the agents used |
//! | [`search`] | Sessions found by what was said in them |
//! | [`files`] | Folders, files and Git changes, for the side panel |
//! | [`monitor`] | What the machine is doing, and each pane's part in it |
//! | [`host`] | Machines reached over SSH, and what runs on them |
//! | [`fonts`] | The typefaces installed on this machine |
//! | [`deck`] | One running Deck, shared by every window and connection |

pub mod agent;
pub mod chat;
pub mod deck;
pub mod domain;
pub mod files;
pub mod folder;
pub mod fonts;
pub mod host;
pub mod import;
pub mod map;
pub mod monitor;
pub mod pane;
mod records;
pub mod search;
pub mod session;
pub mod store;
pub mod usage;

pub use agent::{Agent, Launch};
pub use deck::Deck;
pub use domain::{Domain, DomainId};
pub use map::{Map, Snapshot};
pub use session::{Session, SessionKey};
