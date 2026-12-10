//! Small things Deck remembers between runs.

use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, ensure};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::Store;
use crate::{
    agent::{Agent, acp::Named},
    host::{self, Host},
    model::SessionKey,
};

/// A session Deck keeps what it knows of, as it cannot read its agent's
/// records: one Deck started on a host, or one an agent named in Settings runs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptSession {
    #[serde(flatten)]
    pub key: SessionKey,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
    /// The agent named in Settings that runs it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub acp: Option<String>,
    pub title: String,
    /// The folder it runs in, on the host where it runs on one.
    pub folder: String,
    /// When Deck last ran it, in Unix seconds.
    pub updated: i64,
    /// Whether the person named it in Deck, so the title its host or agent
    /// gives no longer replaces Deck's.
    #[serde(default)]
    pub named: bool,
}

/// The panes open when Deck last stopped, so the next run can open them again.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct OpenPanes {
    /// In the order they were opened.
    pub open: Vec<OpenPane>,
    /// How the panes were tiled, in groups of tabs. Absent when none was open.
    pub layout: Option<Layout>,
}

/// An open pane, with the name of its keeper, which may still run it when
/// Deck next starts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum OpenPane {
    Session {
        session: SessionKey,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keeper: Option<String>,
        /// Whether it showed as a chat, read from the session's record.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        chat: bool,
        /// Whether its keeper runs the agent as a chat, and not in a terminal.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        driven: bool,
        /// What was typed in its chat and not yet sent.
        #[serde(default, skip_serializing_if = "String::is_empty")]
        draft: String,
        /// Whether it began as an agent typed in a shell, and goes back to a
        /// shell when its session ends.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        shell: bool,
    },
    Shell {
        folder: String,
        name: Option<String>,
        /// The host it runs on, reached over SSH. This machine when none.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        host: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        keeper: Option<String>,
        /// Whether it runs in the background, with no tab, until it ends.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        background: bool,
    },
}

/// Panes tiled on screen: a group of tabs, each a pane by its place in
/// [`OpenPanes::open`], with the one in `front` showing; or several parts
/// side by side (`row`) or one above another (`column`), each taking its
/// share of the room.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Layout {
    /// One pane alone, as Deck kept it before it had tabs.
    Pane(usize),
    Tabs {
        tabs: Vec<usize>,
        front: usize,
    },
    Split {
        dir: Direction,
        items: Vec<Layout>,
        sizes: Vec<f64>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Row,
    Column,
}

impl Layout {
    /// Whether every pane it names is open, at most once, every group holds
    /// its front tab, and every split holds two or more parts with a positive
    /// share each.
    fn fits(&self, open: usize, seen: &mut Vec<usize>) -> bool {
        let mut fresh = |index: &usize| {
            let fresh = *index < open && !seen.contains(index);
            seen.push(*index);
            fresh
        };
        match self {
            Self::Pane(index) => fresh(index),
            Self::Tabs { tabs, front } => tabs.contains(front) && tabs.iter().all(fresh),
            Self::Split { items, sizes, .. } => {
                items.len() >= 2
                    && sizes.len() == items.len()
                    && sizes.iter().all(|size| size.is_finite() && *size > 0.0)
                    && items.iter().all(|item| item.fits(open, seen))
            }
        }
    }
}

/// How Deck looks: its theme, light or dark, and its typefaces.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    /// The theme's folder under `ui/themes`.
    pub theme: String,
    pub mode: Mode,
    /// A typeface for the interface in place of the theme's.
    pub interface_font: Option<String>,
    /// A typeface for terminals in place of the theme's.
    pub terminal_font: Option<String>,
    /// The terminal's text size in pixels.
    pub terminal_size: f64,
    /// The terminal's line height, as a multiple of its text size.
    pub line_height: f64,
}

/// Light or dark, or whichever the system is in. A theme with only one mode
/// keeps to it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    System,
    Light,
    Dark,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: "noema".into(),
            mode: Mode::System,
            interface_font: None,
            terminal_font: None,
            terminal_size: 13.0,
            line_height: 1.1,
        }
    }
}

impl Appearance {
    /// The same appearance with blank typefaces left to the theme, or a
    /// refusal of what no theme or terminal could take.
    fn checked(mut self) -> Result<Self> {
        let theme = &self.theme;
        ensure!(
            (1..=40).contains(&theme.len())
                && theme
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-'),
            "A theme's name is lowercase letters, digits and dashes"
        );
        for font in [&mut self.interface_font, &mut self.terminal_font] {
            *font =
                font.as_deref().map(str::trim).filter(|name| !name.is_empty()).map(String::from);
            if let Some(name) = font {
                ensure!(
                    name.chars().count() <= 100
                        && !name.chars().any(|c| c.is_control() || "{};".contains(c)),
                    "That is not a typeface's name"
                );
            }
        }
        ensure!((9.0..=24.0).contains(&self.terminal_size), "Text size is from 9 to 24");
        ensure!((1.0..=2.0).contains(&self.line_height), "Line height is from 1 to 2");
        Ok(self)
    }
}

/// Who uses this copy of Deck: a name and a picture, shown on the Profile
/// page and at the foot of the list. Deck has no accounts; this stays in the
/// store on this machine.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: Option<String>,
    /// A small square picture, as a `data:` URL the interface made from the
    /// image chosen.
    pub avatar: Option<String>,
}

/// The largest picture kept, in bytes of its `data:` URL.
const AVATAR_LIMIT: usize = 400_000;

impl Profile {
    /// The same profile with a blank name left out, or a refusal of a name or
    /// picture that is not one.
    fn checked(mut self) -> Result<Self> {
        self.name =
            self.name.as_deref().map(str::trim).filter(|name| !name.is_empty()).map(String::from);
        if let Some(name) = &self.name {
            ensure!(
                name.chars().count() <= 60 && !name.chars().any(char::is_control),
                "A name is one line of at most 60 characters"
            );
        }
        if let Some(avatar) = &self.avatar {
            let data = ["png", "jpeg", "webp"]
                .iter()
                .find_map(|kind| avatar.strip_prefix(&format!("data:image/{kind};base64,")));
            ensure!(
                avatar.len() <= AVATAR_LIMIT
                    && data.is_some_and(|data| {
                        data.bytes()
                            .all(|byte| byte.is_ascii_alphanumeric() || b"+/=".contains(&byte))
                    }),
                "A picture is a PNG, JPEG or WebP image of at most 400 KB"
            );
        }
        Ok(self)
    }
}

/// The keys the person moved Deck's shortcuts to, by the action each runs,
/// such as `split_right` to `mod+shift+KeyR`. A key is the modifiers it is
/// held with, `mod` (Command, or Control elsewhere), `ctrl`, `alt` and
/// `shift`, then the key's code as the browser names it. An action left out
/// keeps the interface's own key.
pub type Shortcuts = BTreeMap<String, String>;

/// The same shortcuts, or a refusal of a name or key that is not one, or of
/// one key given to two actions.
fn checked_shortcuts(shortcuts: Shortcuts) -> Result<Shortcuts> {
    ensure!(shortcuts.len() <= 64, "Too many shortcuts");
    let mut keys = BTreeSet::new();
    for (action, key) in &shortcuts {
        ensure!(
            (1..=32).contains(&action.len())
                && action.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'_'),
            "An action's name is lowercase letters and underscores"
        );
        let mut parts: Vec<&str> = key.split('+').collect();
        let code = parts.pop().unwrap_or_default();
        let mut held = BTreeSet::new();
        ensure!(
            (1..=20).contains(&code.len())
                && code.bytes().all(|byte| byte.is_ascii_alphanumeric())
                && parts.iter().all(
                    |part| ["mod", "ctrl", "alt", "shift"].contains(part) && held.insert(*part)
                )
                && (held.contains("mod") || held.contains("ctrl")),
            "A shortcut is held with Command or Control, as `mod+KeyB`"
        );
        ensure!(keys.insert(key.as_str()), "One key cannot run two actions");
    }
    Ok(shortcuts)
}

impl Store {
    /// The folder the last new session was started in.
    pub fn last_folder(&self) -> Result<Option<PathBuf>> {
        Ok(self.setting("last_folder")?.map(PathBuf::from))
    }

    pub fn set_last_folder(&self, folder: &Path) -> Result<()> {
        self.set_setting("last_folder", folder.to_str().context("The folder's name is not text")?)
    }

    /// The agent the last new session was started with.
    pub fn last_agent(&self) -> Result<Agent> {
        Ok(self.setting("last_agent")?.and_then(|name| name.parse().ok()).unwrap_or_default())
    }

    pub fn set_last_agent(&self, agent: Agent) -> Result<()> {
        self.set_setting("last_agent", agent.name())
    }

    /// The sessions Deck started that their agents had not stored when it
    /// last told them.
    pub fn unstored(&self) -> Result<Vec<SessionKey>> {
        self.json("unstored_sessions")
    }

    pub fn set_unstored(&self, sessions: &[SessionKey]) -> Result<()> {
        self.set_json("unstored_sessions", sessions)
    }

    /// The panes open when Deck last stopped. What an older or newer Deck
    /// wrote and this one cannot read is dropped.
    pub fn open_panes(&self) -> Result<OpenPanes> {
        self.json("open_panes")
    }

    /// Keeps `panes`, leaving out a layout that names a pane not open.
    pub fn set_open_panes(&self, mut panes: OpenPanes) -> Result<()> {
        let fits = panes
            .layout
            .as_ref()
            .is_none_or(|layout| layout.fits(panes.open.len(), &mut Vec::new()));
        if !fits {
            panes.layout = None;
        }
        self.set_json("open_panes", &panes)
    }

    /// The sessions Deck keeps itself, under the name they were kept by when
    /// only hosts' were.
    pub fn kept_sessions(&self) -> Result<Vec<KeptSession>> {
        self.json("remote_sessions")
    }

    /// Keeps `session`, in place of what was kept of it before.
    pub fn keep_session(&self, session: KeptSession) -> Result<()> {
        let mut sessions = self.kept_sessions()?;
        sessions.retain(|kept| kept.key != session.key);
        sessions.push(session);
        self.set_json("remote_sessions", &sessions)
    }

    /// Keeps only the sessions that `keep` says to.
    pub fn retain_kept(&self, keep: impl Fn(&KeptSession) -> bool) -> Result<()> {
        let mut sessions = self.kept_sessions()?;
        let before = sessions.len();
        sessions.retain(keep);
        if sessions.len() == before {
            return Ok(());
        }
        self.set_json("remote_sessions", &sessions)
    }

    /// The agents named in Settings, each run by a command that speaks ACP.
    pub fn named_agents(&self) -> Result<Vec<Named>> {
        self.json("acp_agents")
    }

    pub fn set_named_agents(&self, named: &[Named]) -> Result<()> {
        self.set_json("acp_agents", named)
    }

    /// The hosts added in Deck, and the folder kept for each host of the
    /// person's `ssh` config. What this Deck cannot read is none.
    pub fn hosts(&self) -> Result<Vec<Host>> {
        self.json("hosts")
    }

    /// Keeps `host`, in place of the one called `was` when it was renamed.
    pub fn save_host(&self, host: Host, was: Option<&str>) -> Result<()> {
        let host = host::checked(host)?;
        let mut hosts = self.hosts()?;
        hosts.retain(|kept| kept.name != host.name && Some(kept.name.as_str()) != was);
        hosts.push(host);
        self.set_json("hosts", &hosts)
    }

    /// Forgets what Deck keeps of the host called `name`.
    pub fn remove_host(&self, name: &str) -> Result<()> {
        let mut hosts = self.hosts()?;
        hosts.retain(|kept| kept.name != name);
        self.set_json("hosts", &hosts)
    }

    /// How Deck looks. What an older or newer Deck wrote and this one cannot
    /// read is the default.
    pub fn appearance(&self) -> Result<Appearance> {
        self.json("appearance")
    }

    pub fn set_appearance(&self, appearance: Appearance) -> Result<()> {
        self.set_json("appearance", &appearance.checked()?)
    }

    /// The shortcuts moved to other keys. What an older or newer Deck wrote
    /// and this one cannot read is none.
    pub fn shortcuts(&self) -> Result<Shortcuts> {
        self.json("shortcuts")
    }

    pub fn set_shortcuts(&self, shortcuts: Shortcuts) -> Result<()> {
        self.set_json("shortcuts", &checked_shortcuts(shortcuts)?)
    }

    /// Who uses this copy of Deck. What an older or newer Deck wrote and this
    /// one cannot read is no one.
    pub fn profile(&self) -> Result<Profile> {
        self.json("profile")
    }

    pub fn set_profile(&self, profile: Profile) -> Result<()> {
        self.set_json("profile", &profile.checked()?)
    }

    /// The setting `name` as JSON, or the default when it is unset or this
    /// Deck cannot read it.
    fn json<T: DeserializeOwned + Default>(&self, name: &str) -> Result<T> {
        let text = self.setting(name)?;
        Ok(text.and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default())
    }

    fn set_json<T: Serialize + ?Sized>(&self, name: &str, value: &T) -> Result<()> {
        self.set_setting(name, &serde_json::to_string(value)?)
    }

    fn setting(&self, name: &str) -> Result<Option<String>> {
        let value = self
            .connection
            .query_row("SELECT value FROM setting WHERE name = ?1", [name], |row| row.get(0))
            .optional()?;
        Ok(value)
    }

    fn set_setting(&self, name: &str, value: &str) -> Result<()> {
        self.connection.execute(
            "INSERT OR REPLACE INTO setting (name, value) VALUES (?1, ?2)",
            [name, value],
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_folder_is_remembered_and_reassigned() -> Result<()> {
        let store = Store::in_memory()?;
        assert_eq!(store.last_folder()?, None);

        store.set_last_folder(Path::new("/work/a"))?;
        store.set_last_folder(Path::new("/work/b"))?;

        assert_eq!(store.last_folder()?, Some("/work/b".into()));
        Ok(())
    }

    #[test]
    fn open_panes_are_remembered_and_unreadable_ones_forgotten() -> Result<()> {
        let store = Store::in_memory()?;
        assert_eq!(store.open_panes()?, OpenPanes::default());
        let session = SessionKey { agent: Agent::Claude, id: "a".into() };
        let open = vec![
            OpenPane::Session {
                session,
                keeper: Some("19ad-1".into()),
                chat: true,
                driven: true,
                draft: "Half a thought".into(),
                shell: true,
            },
            OpenPane::Shell {
                folder: "~/work".into(),
                name: Some("Build".into()),
                host: None,
                keeper: Some("19a-3".into()),
                background: true,
            },
            OpenPane::Shell {
                folder: "~".into(),
                name: None,
                host: Some("lab".into()),
                keeper: None,
                background: false,
            },
        ];
        // Two tabs beside a pane kept before Deck had tabs.
        let tabs = Layout::Tabs { tabs: vec![1, 2], front: 2 };
        let layout = Layout::Split {
            dir: Direction::Row,
            items: vec![Layout::Pane(0), tabs],
            sizes: vec![0.6, 0.4],
        };
        let panes = OpenPanes { open, layout: Some(layout) };

        store.set_open_panes(panes.clone())?;
        assert_eq!(store.open_panes()?, panes);

        let twice = Layout::Split {
            dir: Direction::Row,
            items: vec![Layout::Pane(0), Layout::Pane(0)],
            sizes: vec![1.0, 1.0],
        };
        let frontless = Layout::Tabs { tabs: vec![0, 1], front: 2 };
        let shared = Layout::Split {
            dir: Direction::Row,
            items: vec![Layout::Tabs { tabs: vec![0, 1], front: 0 }, Layout::Pane(1)],
            sizes: vec![1.0, 1.0],
        };
        for wrong in [Layout::Pane(3), twice, frontless, shared] {
            store.set_open_panes(OpenPanes { layout: Some(wrong), ..panes.clone() })?;
            assert_eq!(store.open_panes()?.layout, None);
        }

        store.set_setting("open_panes", r#"{"open":[{"kind":"window"}]}"#)?;
        assert_eq!(store.open_panes()?, OpenPanes::default());
        Ok(())
    }

    #[test]
    fn shortcuts_are_kept_and_a_key_that_is_not_one_is_refused() -> Result<()> {
        let store = Store::in_memory()?;
        assert!(store.shortcuts()?.is_empty());
        let moved = Shortcuts::from([
            ("split_right".into(), "mod+shift+KeyR".into()),
            ("fit".into(), "ctrl+alt+Digit9".into()),
        ]);
        store.set_shortcuts(moved.clone())?;
        assert_eq!(store.shortcuts()?, moved);

        let wrong = [
            ("Split".into(), "mod+KeyR".into()),
            ("split".into(), "shift+KeyR".into()),
            ("split".into(), "mod+mod+KeyR".into()),
            ("split".into(), "mod+Key R".into()),
        ];
        for (action, key) in wrong {
            assert!(store.set_shortcuts(Shortcuts::from([(action, key)])).is_err());
        }
        let twice =
            Shortcuts::from([("a".into(), "mod+KeyA".into()), ("b".into(), "mod+KeyA".into())]);
        assert!(store.set_shortcuts(twice).is_err());
        assert_eq!(store.shortcuts()?, moved);
        Ok(())
    }

    #[test]
    fn a_profile_is_kept_and_a_picture_that_is_not_one_is_refused() -> Result<()> {
        let store = Store::in_memory()?;
        assert_eq!(store.profile()?, Profile::default());
        let avatar = Some("data:image/png;base64,iVBORw0KGgo=".to_owned());
        store.set_profile(Profile { name: Some("  Ada ".into()), avatar: avatar.clone() })?;
        assert_eq!(store.profile()?, Profile { name: Some("Ada".into()), avatar });
        let wrong = [
            Profile { name: Some("a\nb".into()), avatar: None },
            Profile { name: None, avatar: Some("data:text/html;base64,PGI+".into()) },
            Profile { name: None, avatar: Some("data:image/png;base64,\"><b>".into()) },
        ];
        for profile in wrong {
            assert!(store.set_profile(profile).is_err());
        }
        store.set_profile(Profile { name: Some(" ".into()), avatar: None })?;
        assert_eq!(store.profile()?, Profile::default());
        Ok(())
    }

    #[test]
    fn appearance_is_checked_and_blank_typefaces_go_to_the_theme() -> Result<()> {
        let store = Store::in_memory()?;
        assert_eq!(store.appearance()?, Appearance::default());

        let chosen = Appearance {
            theme: "galaxy".into(),
            mode: Mode::Dark,
            interface_font: Some("  ".into()),
            terminal_font: Some(" JetBrains Mono ".into()),
            terminal_size: 14.0,
            line_height: 1.25,
        };
        store.set_appearance(chosen.clone())?;
        let kept = store.appearance()?;
        assert_eq!(kept.interface_font, None);
        assert_eq!(kept.terminal_font.as_deref(), Some("JetBrains Mono"));
        assert_eq!((kept.theme.as_str(), kept.mode), ("galaxy", Mode::Dark));

        let wrong = [
            Appearance { theme: "../x".into(), ..chosen.clone() },
            Appearance { terminal_font: Some("a; b".into()), ..chosen.clone() },
            Appearance { terminal_size: 40.0, ..chosen.clone() },
            Appearance { line_height: 0.5, ..chosen },
        ];
        for appearance in wrong {
            assert!(store.set_appearance(appearance).is_err());
        }
        assert_eq!(store.appearance()?, kept);
        Ok(())
    }
}
