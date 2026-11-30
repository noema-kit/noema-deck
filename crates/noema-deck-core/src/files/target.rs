//! A file or folder to show in Deck's window, as other programs ask for it:
//! a `file://` address from the Finder's Open With, a `noema-deck://open`
//! address that also names a line, or `path:line:column` typed in a shell.

use std::{fmt::Write, path::Path};

use anyhow::Result;
use serde::Serialize;

use crate::pane::link::{self, decode, file_path, locate_at};

/// The scheme of Deck's own addresses.
const SCHEME: &str = "noema-deck";

/// A file or folder, and in a file the line and column to go to.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Target {
    pub path: String,
    pub line: Option<u32>,
    pub column: Option<u32>,
}

impl Target {
    /// What `address` asks to show: `file:///path`, or
    /// `noema-deck://open?path=…&line=…&column=…`. Any other address asks
    /// nothing, so a page cannot make Deck do more than show a file.
    #[must_use]
    pub fn from_address(address: &str) -> Option<Self> {
        if let Some(path) = file_path(address) {
            return Some(Self { path, line: None, column: None });
        }
        let query = address.strip_prefix(&format!("{SCHEME}://open?"))?;
        let mut target = Self { path: String::new(), line: None, column: None };
        for pair in query.split('&') {
            let Some((name, value)) = pair.split_once('=') else { continue };
            let value = decode(&value.replace('+', " "));
            match name {
                "path" => target.path = value,
                "line" => target.line = value.parse().ok(),
                "column" => target.column = value.parse().ok(),
                _ => {}
            }
        }
        Path::new(&target.path).is_absolute().then_some(target)
    }

    /// What `text`, typed in a shell in `folder`, names: a path that is there,
    /// maybe followed by a line and a column, as `src/main.rs:12:5`.
    #[must_use]
    pub fn from_typed(text: &str, folder: &Path) -> Option<Self> {
        let (path, line, column) = locate_at(text, folder)?;
        let path = path.canonicalize().unwrap_or(path);
        Some(Self { path: path.display().to_string(), line, column })
    }

    /// Shows this target in Deck's window, starting Deck if need be: the
    /// system hands Deck's own address to the app that claims it.
    pub fn show(&self) -> Result<()> {
        link::run(&[self.address().as_ref()])
    }

    /// Deck's own address for this target, which the system hands to the
    /// window, starting it if need be.
    #[must_use]
    pub fn address(&self) -> String {
        let mut address = format!("{SCHEME}://open?path={}", encode(&self.path));
        if let Some(line) = self.line {
            let _ = write!(address, "&line={line}");
        }
        if let Some(column) = self.column {
            let _ = write!(address, "&column={column}");
        }
        address
    }
}

/// `text` with every byte but letters, digits, `-._~/` written `%XX`.
fn encode(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            encoded.push(char::from(byte));
        } else {
            let _ = write!(encoded, "%{byte:02X}");
        }
    }
    encoded
}

#[cfg(test)]
mod tests {
    use std::fs;

    use anyhow::Result;

    use super::*;

    #[test]
    fn an_address_round_trips() {
        let target = Target { path: "/notes/a b+c.md".into(), line: Some(12), column: Some(5) };
        assert_eq!(target.address(), "noema-deck://open?path=/notes/a%20b%2Bc.md&line=12&column=5");
        assert_eq!(Target::from_address(&target.address()), Some(target));
        let file = Target::from_address("file:///notes/a%20b.md");
        assert_eq!(file.map(|target| target.path), Some("/notes/a b.md".into()));
        assert_eq!(Target::from_address("noema-deck://open?path=relative.md"), None);
        assert_eq!(Target::from_address("noema-deck://run?path=/bin/sh"), None);
        assert_eq!(Target::from_address("https://example.com/a.md"), None);
    }

    #[test]
    fn a_typed_path_may_name_a_line_and_a_column() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let base = folder.path().canonicalize()?;
        fs::write(base.join("main.rs"), "")?;
        let main = base.join("main.rs").display().to_string();
        let target = |text| {
            Target::from_typed(text, &base).map(|target| (target.path, target.line, target.column))
        };
        assert_eq!(target("main.rs"), Some((main.clone(), None, None)));
        assert_eq!(target("main.rs:12"), Some((main.clone(), Some(12), None)));
        assert_eq!(target("main.rs:12:5"), Some((main, Some(12), Some(5))));
        assert_eq!(target("other.rs:1"), None);
        Ok(())
    }
}
