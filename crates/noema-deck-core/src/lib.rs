//! The core of Noema Deck: agent sessions arranged on a map of domains.
//!
//! Sessions stay with the agent that created them. Deck keeps the domains, the
//! links between them and which sessions belong to which domains, and runs an
//! agent's own interface in shell panes.
//!
//! | Module | Holds |
//! | --- | --- |
//! | [`deck`] | One running Deck, shared by every window and connection |
//! | [`model`] | The things on the map: sessions, domains, and folders as shown |
//! | [`store`] | Deck's own records, in one `SQLite` file |
//! | [`map`] | The map as a whole, the requests that change it, and imports |
//! | [`agent`] | The agents, each a type that does what Deck asks of it, by one interface, and the files they keep |
//! | [`chat`] | A session as a chat: the events an agent's records and frames are read into |
//! | [`usage`] | The tokens the agents used, and how much of each plan |
//! | [`search`] | Sessions found by what was said in them |
//! | [`pane`] | Shell panes on pseudoterminals, each held by a keeper |
//! | [`files`] | Folders, files and Git changes, for the side panel |
//! | [`host`] | Machines reached over SSH, and what runs on them |
//! | [`system`] | This machine: what it is doing, and its typefaces |

pub mod agent;
pub mod chat;
pub mod deck;
pub mod files;
pub mod host;
pub mod map;
pub mod model;
pub mod pane;
pub mod search;
pub mod store;
pub mod system;
pub mod usage;

pub use agent::{Agent, Launch};
pub use deck::Deck;
pub use map::{Map, Snapshot};
pub use model::{Domain, DomainId, Session, SessionKey};
