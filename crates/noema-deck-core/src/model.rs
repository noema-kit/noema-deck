//! The things Deck works with: sessions, the domains they are grouped
//! under, and folders as a person sees and types them.

pub mod domain;
pub mod folder;
pub mod session;

pub use self::{
    domain::{Domain, DomainId, Seed},
    session::{Session, SessionKey},
};
