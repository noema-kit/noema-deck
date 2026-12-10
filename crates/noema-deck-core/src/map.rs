//! The map: every domain, link and assignment, joined with the sessions the
//! agent lists. One request goes in and one snapshot comes out.

mod arrange;
pub mod import;
mod request;
mod snapshot;

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    time::SystemTime,
};

use anyhow::{Context, Result, ensure};
use uuid::Uuid;

pub use self::{
    request::Request,
    snapshot::{DomainView, MissingSession, SessionView, Snapshot},
};
use crate::{
    agent::{self, Agent, Homes, Launch, acp, claude},
    host::{self, Host, Secret, secret},
    model::{DomainId, Session, SessionKey, folder, session::unix_seconds},
    pane::PaneId,
    store::{self, KeptSession, Store},
};

pub struct Map {
    store: Store,
    homes: Homes,
    listing: agent::Listing,
    /// The sessions Deck started that their agent has not stored yet, then
    /// every session the agents list.
    sessions: Vec<Session>,
    /// Sessions Deck started that their agent has not stored yet. Claude Code
    /// stores a session at its first prompt.
    started: Vec<Started>,
    /// Keys Deck gave sessions before their agent chose their IDs, each with
    /// the key it became, so the interface can follow.
    replaced: Vec<(SessionKey, SessionKey)>,
}

struct Started {
    /// The pane the session runs in.
    pane: PaneId,
    key: SessionKey,
    /// The name it was given, written to the session once the agent stores it.
    name: Option<String>,
    /// How to recognise it, for an agent that chooses the ID itself.
    unknown: Option<Unknown>,
    /// The agent named in Settings that runs it, which tells its ID.
    acp: Option<String>,
}

impl From<KeptSession> for Session {
    fn from(kept: KeptSession) -> Self {
        Self {
            key: kept.key,
            title: kept.title,
            folder: Some(kept.folder.into()),
            updated: kept.updated,
            host: kept.host,
            acp: kept.acp,
        }
    }
}

/// The time now, in Unix seconds.
fn now() -> i64 {
    unix_seconds(SystemTime::now())
}

/// The start of the key a session has until its agent chooses the ID.
const STAND_IN: &str = "new-";

/// A session whose agent chooses its ID: it is the first one the agent lists
/// in its folder that was not listed before it started.
struct Unknown {
    folder: PathBuf,
    listed: HashSet<String>,
}

/// A session about to start: its key, and the command that starts it.
pub struct Plan {
    pub key: SessionKey,
    pub launch: Launch,
    unknown: Option<Unknown>,
    /// For a session on a host: the host's name, and the folder there.
    remote: Option<(String, String)>,
    /// For a session of an agent named in Settings: its name.
    acp: Option<String>,
}

impl Plan {
    /// The folder on the host a session there starts in.
    #[must_use]
    pub fn host_folder(&self) -> Option<&str> {
        self.remote.as_ref().map(|(_, folder)| folder.as_str())
    }
}

impl Map {
    /// Opens the store at `store` and reads the agents' sessions from `homes`.
    pub fn open(store: &Path, homes: Homes) -> Result<Self> {
        let mut map = Self {
            store: Store::open(store)?,
            homes,
            listing: agent::Listing::default(),
            sessions: Vec::new(),
            started: Vec::new(),
            replaced: Vec::new(),
        };
        map.refresh()?;
        Ok(map)
    }

    /// Opens the store at `store`, or the per-user one, beside the agents' own
    /// sessions.
    pub fn at(store: Option<&Path>) -> Result<Self> {
        Self::open(&store::path(store)?, Homes::find()?)
    }

    /// Where the agents keep their sessions.
    #[must_use]
    pub fn homes(&self) -> &Homes {
        &self.homes
    }

    /// Carries out a request and answers with the map as it then stands.
    pub fn handle(&mut self, request: Request) -> Result<Snapshot> {
        match request {
            Request::Snapshot => {}
            Request::Refresh => self.refresh()?,
            Request::AddDomain { name, parent, position } => {
                self.store.add_domain(&name, parent, position)?;
            }
            Request::Import { folder, parent, position, depth } => {
                let depth = depth.unwrap_or(import::DEPTH);
                self.import(&folder::from_label(&folder), parent, position, depth)?;
            }
            Request::RenameDomain { domain, name } => self.store.rename_domain(domain, &name)?,
            Request::MoveDomain { domain, x, y } => self.store.move_domains(&[(domain, x, y)])?,
            Request::Arrange => {
                let places = arrange::arrangement(&self.store.domains()?, &self.store.links()?);
                self.store.move_domains(&places)?;
            }
            Request::MoveDomains { moves } => self.store.move_domains(&moves)?,
            Request::DeleteDomain { domain } => {
                self.store.delete_domain(domain)?;
                self.let_go()?;
            }
            Request::Link { parent, child } => self.store.link(parent, child)?,
            Request::Unlink { parent, child } => self.store.unlink(parent, child)?,
            Request::Assign { domain, sessions } => {
                for session in &sessions {
                    self.store.assign(domain, session)?;
                }
            }
            Request::Unassign { domain, session } => {
                self.store.unassign(domain, &session)?;
                self.let_go()?;
            }
            Request::RenameSession { session, title } => self.rename_session(&session, &title)?,
            Request::KeepPanes { panes } => self.store.set_open_panes(panes)?,
            Request::SetAppearance { appearance } => self.store.set_appearance(appearance)?,
            Request::SetShortcuts { shortcuts } => self.store.set_shortcuts(shortcuts)?,
            Request::SetProfile { profile } => self.store.set_profile(profile)?,
            Request::SaveHost { host, was, password } => {
                self.keep_host(host, was.as_deref(), password.as_ref().map(Secret::as_str))?;
            }
            Request::RemoveHost { name } => {
                if self.keeps_password(&name)? {
                    secret::forget(&name);
                }
                self.store.remove_host(&name)?;
            }
            Request::SetAgents { agents } => self.store.set_named_agents(&acp::clean(agents)?)?,
        }
        self.snapshot()
    }

    /// Keeps a host with what the person gave for its password: a new one
    /// goes to the Keychain, an empty one is forgotten, and none leaves the
    /// one kept, which follows the host to a new name. Whether one is kept
    /// is Deck's to say, whatever the interface sent.
    fn keep_host(&self, host: Host, was: Option<&str>, password: Option<&str>) -> Result<()> {
        let host = host::checked(host)?;
        let old = was.unwrap_or(&host.name);
        let had = self.keeps_password(old)?;
        let password = match password {
            Some("") | None if !had => false,
            Some("") => {
                secret::forget(old);
                false
            }
            Some(new) => {
                if had && old != host.name {
                    secret::forget(old);
                }
                secret::keep(&host.name, new)?;
                true
            }
            None if old != host.name => {
                let moved = secret::kept(old);
                if let Some(kept) = &moved {
                    secret::keep(&host.name, kept)?;
                }
                secret::forget(old);
                moved.is_some()
            }
            None => true,
        };
        self.store.save_host(Host { password, ..host }, was)
    }

    /// Whether a password is kept for the host called `name`.
    fn keeps_password(&self, name: &str) -> Result<bool> {
        Ok(self.store.hosts()?.iter().any(|kept| kept.name == name && kept.password))
    }

    /// The host called `name`, or `name` taken as an address.
    pub fn host(&self, name: &str) -> Result<Host> {
        host::find(&self.store.hosts()?, name)
    }

    /// Every host Deck knows.
    pub fn hosts(&self) -> Result<Vec<Host>> {
        Ok(host::all(&self.store.hosts()?))
    }

    pub fn snapshot(&self) -> Result<Snapshot> {
        let waiting = self.started.iter().map(|started| started.key.clone()).collect();
        Snapshot::of(&self.store, &self.sessions, &self.replaced, waiting)
    }

    /// A session known at the last refresh.
    #[must_use]
    pub fn session(&self, key: &SessionKey) -> Option<&Session> {
        self.sessions.iter().find(|session| &session.key == key)
    }

    /// The files a session is kept in, and the folder its agent worked in.
    pub fn records(&self, key: &SessionKey) -> Result<(Vec<PathBuf>, Option<PathBuf>)> {
        let folder = self.session(key).and_then(|session| session.folder.clone());
        Ok((self.listing.records(&self.homes, key)?, folder))
    }

    /// Adds a domain and answers with its ID.
    pub fn add_domain(&mut self, name: &str, parent: Option<DomainId>) -> Result<DomainId> {
        self.store.add_domain(name, parent, None)
    }

    /// Adds `folder` and the folders up to `depth` levels inside it as a tree
    /// of domains, and answers with how many were added.
    pub fn import(
        &mut self,
        folder: &Path,
        parent: Option<DomainId>,
        position: Option<(f64, f64)>,
        depth: usize,
    ) -> Result<usize> {
        let origin = match position {
            Some(position) => position,
            None => self.store.free_spot(parent)?,
        };
        let seeds = import::seeds(folder, depth, origin)?;
        Ok(self.store.add_domains(&seeds, parent)?.len())
    }

    /// Plans a new session with `agent` on `domain`, in `folder` and under
    /// `name` if one is given: on this machine, or on `host`, where `folder`
    /// then is. An agent named in Settings is named by `acp`. Nothing is
    /// recorded until it is running.
    pub fn plan_start(
        &mut self,
        domain: DomainId,
        agent: Agent,
        folder: &str,
        name: Option<&str>,
        host: Option<&Host>,
        acp: Option<&str>,
    ) -> Result<Plan> {
        self.store.require(domain)?;
        let id = Uuid::new_v4().to_string();
        if let Some(host) = host {
            // Deck cannot read a host's records, so it can follow only a
            // session whose ID it chose, which only Claude Code takes.
            ensure!(
                agent == Agent::Claude,
                "On a host, Deck starts Claude Code sessions for now. Codex and Antigravity choose a session's ID themselves, and Deck cannot read it there yet."
            );
            let folder = host.folder_for(folder).unwrap_or("~").to_owned();
            let command = claude::on_host(claude::start_args(&id, name));
            let launch = host::running(host, &folder, &command)?;
            let remote = Some((host.name.clone(), folder));
            let key = SessionKey { agent, id };
            return Ok(Plan { key, launch, unknown: None, remote, acp: None });
        }
        let folder = folder::from_label(folder);
        if agent == Agent::Acp {
            // It tells the session's ID once it has opened the session.
            let named = self.named(acp.context("Choose an agent named in Settings")?)?;
            let launch = named.launch(&folder)?;
            let canonical = fs::canonicalize(&folder).unwrap_or(folder);
            let unknown = Some(Unknown { folder: canonical, listed: HashSet::new() });
            let key = SessionKey { agent, id: format!("{STAND_IN}{id}") };
            return Ok(Plan { key, launch, unknown, remote: None, acp: Some(named.name) });
        }
        let behaviour = agent.behaviour();
        let launch = behaviour.start(&id, &folder, name)?;
        if behaviour.takes_id() {
            let key = SessionKey { agent, id };
            return Ok(Plan { key, launch, unknown: None, remote: None, acp: None });
        }
        let canonical = fs::canonicalize(&folder).unwrap_or_else(|_| folder.clone());
        // A session is known by being the first new one in its folder, so a
        // second could take the first one's ID.
        let waiting = self.started.iter().any(|started| {
            started.key.agent == agent
                && started.unknown.as_ref().is_some_and(|unknown| unknown.folder == canonical)
        });
        ensure!(
            !waiting,
            "A new session of this agent in this folder still waits for its first prompt. Give it one, or start this one in another folder."
        );
        self.refresh()?;
        let listed = self.sessions.iter().filter(|session| session.key.agent == agent);
        let unknown = Unknown {
            folder: canonical,
            listed: listed.map(|session| session.key.id.clone()).collect(),
        };
        // A stand-in until the agent has chosen the ID.
        let key = SessionKey { agent, id: format!("{STAND_IN}{id}") };
        Ok(Plan { key, launch, unknown: Some(unknown), remote: None, acp: None })
    }

    /// The agent named `name` in Settings.
    pub fn named(&self, name: &str) -> Result<acp::Named> {
        let named = self.store.named_agents()?.into_iter().find(|named| named.name == name);
        named.with_context(|| format!("Settings names no agent called {name}"))
    }

    /// Assigns the session now running in `pane` to `domain`, so it shows there
    /// before the agent has stored it.
    pub fn record_start(
        &mut self,
        domain: DomainId,
        plan: Plan,
        pane: PaneId,
        name: Option<&str>,
    ) -> Result<()> {
        let Plan { key, launch, unknown, remote, acp } = plan;
        self.store.assign(domain, &key)?;
        self.store.set_last_agent(key.agent)?;
        let name = name.and_then(agent::clean_title);
        let title = name.clone().unwrap_or_else(|| "New session".into());
        if let Some((host, folder)) = remote {
            // Deck keeps what it knows of a session on a host, as nothing here lists it.
            let host = Some(host);
            let kept =
                KeptSession { key, host, acp: None, title, folder, updated: now(), named: false };
            self.store.keep_session(kept.clone())?;
            self.sessions.insert(0, kept.into());
            return Ok(());
        }
        self.store.set_last_folder(&launch.folder)?;
        let session = Session {
            key: key.clone(),
            title,
            folder: Some(launch.folder),
            updated: now(),
            host: None,
            acp: acp.clone(),
        };
        self.sessions.insert(0, session);
        self.started.push(Started { pane, key, name, unknown, acp });
        self.keep_started()
    }

    /// Gives the session started in `pane` the ID its agent told, where the
    /// agent chose it: it is then known by it before the agent lists it.
    pub fn identify(&mut self, pane: PaneId, id: &str) -> Result<Option<SessionKey>> {
        let Some(started) = self.started.iter_mut().find(|started| started.pane == pane) else {
            return Ok(None);
        };
        let Some(unknown) = started.unknown.take() else { return Ok(None) };
        let found = SessionKey { agent: started.key.agent, id: id.to_owned() };
        self.store.rekey(&started.key, &found)?;
        for session in self.sessions.iter_mut().filter(|session| session.key == started.key) {
            session.key = found.clone();
        }
        self.replaced.push((started.key.clone(), found.clone()));
        started.key = found.clone();
        // An agent named in Settings lists nothing, so Deck keeps the session itself.
        if let Some(acp) = started.acp.clone() {
            let kept = KeptSession {
                key: found.clone(),
                host: None,
                acp: Some(acp),
                title: started.name.clone().unwrap_or_else(|| "New session".into()),
                folder: unknown.folder.display().to_string(),
                updated: now(),
                named: started.name.is_some(),
            };
            self.store.keep_session(kept)?;
            self.started.retain(|started| started.pane != pane);
            self.refresh()?;
        }
        self.keep_started()?;
        Ok(Some(found))
    }

    /// Drops the sessions an earlier run started that their agents had not
    /// stored, and still do not list. Their panes ended with that run, or
    /// cannot open again on a session nothing lists, so they would stay in
    /// their domains as missing sessions for good.
    pub fn forget_unstored(&mut self) -> Result<()> {
        let unstored = self.store.unstored()?;
        for (_, key) in self.store.assignments()? {
            let never = unstored.contains(&key) && self.session(&key).is_none();
            if key.id.starts_with(STAND_IN) || never {
                self.store.forget_session(&key)?;
            }
        }
        self.keep_started()
    }

    /// Notes the sessions started and not stored yet, for the next run to
    /// let go of those it finds never were.
    fn keep_started(&self) -> Result<()> {
        let keys: Vec<_> = self.started.iter().map(|started| started.key.clone()).collect();
        self.store.set_unstored(&keys)
    }

    /// Tidies up after `pane` closed. A session started there that never got a
    /// prompt was never stored, so it leaves its domains instead of going missing.
    pub fn settle(&mut self, pane: PaneId) -> Result<()> {
        self.refresh()?;
        let Some(index) = self.started.iter().position(|started| started.pane == pane) else {
            return Ok(());
        };
        let Started { key, .. } = self.started.remove(index);
        self.sessions.retain(|session| session.key != key);
        self.store.forget_session(&key)?;
        self.keep_started()
    }

    /// Gives a session Deck keeps a title in its record of it: the one its
    /// host or agent gives, unless the person has `named` it in Deck since,
    /// or the name the person now gives it. It also counts as used just now.
    pub fn retitle(&mut self, key: &SessionKey, title: &str, named: bool) -> Result<()> {
        let title = agent::title(title)?;
        let kept = self.store.kept_sessions()?.into_iter().find(|kept| &kept.key == key);
        let Some(mut kept) = kept else { return Ok(()) };
        if named || !kept.named {
            kept.title = title;
        }
        kept.named |= named;
        kept.updated = now();
        self.store.keep_session(kept)?;
        self.refresh()
    }

    /// Lets go of the sessions Deck keeps that are in no domain any more.
    /// Nothing else lists them, so they would stay behind unseen.
    fn let_go(&mut self) -> Result<()> {
        let held: HashSet<SessionKey> =
            self.store.assignments()?.into_iter().map(|(_, key)| key).collect();
        self.store.retain_kept(|kept| held.contains(&kept.key))?;
        self.sessions.retain(|session| !session.kept() || held.contains(&session.key));
        Ok(())
    }

    /// Names a session where its agent keeps names, so the agent shows it too.
    /// A session not stored yet keeps the name until it is.
    fn rename_session(&mut self, key: &SessionKey, title: &str) -> Result<()> {
        if let Some(started) = self.started.iter_mut().find(|started| &started.key == key) {
            let name = agent::title(title)?;
            for session in self.sessions.iter_mut().filter(|session| &session.key == key) {
                session.title.clone_from(&name);
            }
            started.name = Some(name);
            return Ok(());
        }
        if self.session(key).is_some_and(Session::kept) {
            return self.retitle(key, title, true);
        }
        ensure!(self.session(key).is_some(), "That session is no longer listed");
        self.listing.rename(&self.homes, key, title)?;
        self.refresh()
    }

    fn refresh(&mut self) -> Result<()> {
        let mut listed = self.listing.sessions(&self.homes);
        self.recognise(&listed)?;
        // A named session the agent has just stored takes its name now.
        for started in &self.started {
            let Some(name) = &started.name else { continue };
            let Some(session) = listed.iter_mut().find(|session| session.key == started.key) else {
                continue;
            };
            if &session.title != name {
                // A name that cannot be written is let go, so later reads still work.
                match self.listing.rename(&self.homes, &session.key, name) {
                    Ok(title) => session.title = title,
                    Err(error) => eprintln!("Name session {}: {error:#}", session.key.id),
                }
            }
        }
        // A session the agent has just stored, which `recognise` may have rekeyed, is waited for no more.
        let waited = self.started.len();
        self.started.retain(|started| !listed.iter().any(|session| session.key == started.key));
        if self.started.len() != waited {
            self.keep_started()?;
        }
        let waiting =
            |session: &Session| self.started.iter().any(|started| started.key == session.key);
        self.sessions.retain(waiting);
        // The sessions Deck keeps take their place by when they were last used.
        self.let_go()?;
        listed.extend(self.store.kept_sessions()?.into_iter().map(Session::from));
        listed.sort_by(|a, b| b.updated.cmp(&a.updated).then_with(|| a.key.cmp(&b.key)));
        self.sessions.extend(listed);
        Ok(())
    }

    /// Gives each started session whose agent chose its ID that ID, once the
    /// agent lists it.
    fn recognise(&mut self, listed: &[Session]) -> Result<()> {
        for index in 0..self.started.len() {
            let Some(unknown) = &self.started[index].unknown else { continue };
            let agent = self.started[index].key.agent;
            let taken = |key: &SessionKey| self.started.iter().any(|started| &started.key == key);
            let found = listed.iter().find(|session| {
                session.key.agent == agent
                    && !unknown.listed.contains(&session.key.id)
                    // Agents may record the folder with its links resolved or not.
                    && session.folder.as_ref().is_some_and(|folder| {
                        fs::canonicalize(folder).as_ref().unwrap_or(folder) == &unknown.folder
                    })
                    && !taken(&session.key)
            });
            let Some(found) = found else { continue };
            let started = &mut self.started[index];
            self.store.rekey(&started.key, &found.key)?;
            self.replaced.push((started.key.clone(), found.key.clone()));
            started.key = found.key.clone();
            started.unknown = None;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use anyhow::Context;
    use serde_json::{Value, json};

    use super::*;

    const LISTED: &str = "11111111-1111-4111-8111-111111111111";
    const OTHER: &str = "22222222-2222-4222-8222-222222222222";
    const PANE: PaneId = PaneId::new(7);

    fn map(folder: &Path) -> Result<Map> {
        let project = folder.join("projects/p");
        fs::create_dir_all(&project)?;
        for (id, title) in [(LISTED, "Listed"), (OTHER, "Other")] {
            let line = json!({ "type": "ai-title", "aiTitle": title, "cwd": "/work" });
            fs::write(project.join(format!("{id}.jsonl")), line.to_string())?;
        }
        let homes = Homes {
            claude: folder.join("projects"),
            codex: folder.join("codex"),
            antigravity: folder.join("antigravity"),
        };
        Map::open(&folder.join("deck.db"), homes)
    }

    /// Sends a request as the interface would and reads the answer the same way.
    fn ask(map: &mut Map, command: &str, args: Value) -> Result<Value> {
        let fields = [("command".to_owned(), command.into()), ("args".to_owned(), args)];
        let request = serde_json::from_value(Value::Object(fields.into_iter().collect()))?;
        Ok(serde_json::to_value(map.handle(request)?)?)
    }

    fn snapshot(map: &Map) -> Result<Value> {
        Ok(serde_json::to_value(map.snapshot()?)?)
    }

    #[test]
    fn a_snapshot_rolls_sessions_up_to_larger_domains() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut map = map(folder.path())?;
        let key = json!({ "agent": "claude", "id": LISTED });
        ask(&mut map, "add_domain", json!({ "name": "Top" }))?;
        ask(&mut map, "add_domain", json!({ "name": "Small", "parent": 1 }))?;

        let snapshot = ask(&mut map, "assign", json!({ "domain": 2, "sessions": [key] }))?;

        assert_eq!(snapshot["links"], json!([[1, 2]]));
        assert_eq!(snapshot["domains"][0]["sessions"], json!([key]));
        assert!(snapshot["domains"][0]["updated"].is_i64());
        let sessions = snapshot["sessions"].as_array().context("sessions")?;
        let listed = sessions.iter().find(|session| session["id"] == LISTED).context("listed")?;
        assert_eq!(listed["domains"], json!([2]));
        assert_eq!(listed["title"], "Listed");
        assert_eq!(listed["folder"], "/work");
        let unassigned = sessions.iter().filter(|session| session["domains"] == json!([])).count();
        assert_eq!(unassigned, 1);
        Ok(())
    }

    #[test]
    fn a_assigned_session_the_agent_no_longer_lists_is_missing() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut map = map(folder.path())?;
        let key = json!({ "agent": "claude", "id": OTHER });
        ask(&mut map, "add_domain", json!({ "name": "Top", "position": [3.5, -2.0] }))?;
        ask(&mut map, "assign", json!({ "domain": 1, "sessions": [key] }))?;
        fs::remove_file(folder.path().join(format!("projects/p/{OTHER}.jsonl")))?;

        let request = serde_json::from_value(json!({ "command": "refresh" }))?;
        let snapshot = serde_json::to_value(map.handle(request)?)?;

        assert_eq!(
            snapshot["missing"],
            json!([{ "agent": "claude", "id": OTHER, "domains": [1] }])
        );
        assert_eq!(snapshot["domains"][0]["updated"], Value::Null);
        assert_eq!(snapshot["domains"][0]["x"], 3.5);
        assert_eq!(snapshot["domains"][0]["y"], -2.0);

        let unassigned = ask(&mut map, "unassign", json!({ "domain": 1, "session": key }))?;
        assert_eq!(unassigned["missing"], json!([]));
        Ok(())
    }

    #[test]
    fn deleting_a_domain_takes_its_assignments_with_it() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut map = map(folder.path())?;
        let key = json!({ "agent": "claude", "id": LISTED });
        ask(&mut map, "add_domain", json!({ "name": "Top" }))?;
        ask(&mut map, "assign", json!({ "domain": 1, "sessions": [key] }))?;

        let snapshot = ask(&mut map, "delete_domain", json!({ "domain": 1 }))?;

        assert_eq!(snapshot["domains"], json!([]));
        let sessions = snapshot["sessions"].as_array().context("sessions")?;
        assert!(sessions.iter().all(|session| session["domains"] == json!([])));
        assert_eq!(snapshot["missing"], json!([]));
        Ok(())
    }

    #[test]
    fn importing_a_folder_adds_its_tree_under_a_domain() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut map = map(folder.path())?;
        fs::create_dir_all(folder.path().join("topics/os/kernel"))?;
        ask(&mut map, "add_domain", json!({ "name": "Top" }))?;
        let topics = folder.path().join("topics");
        let args = json!({ "folder": topics, "parent": 1, "position": [10.0, 20.0] });

        let snapshot = ask(&mut map, "import", args)?;

        let domains = snapshot["domains"].as_array().context("domains")?;
        let names: Vec<_> = domains.iter().map(|domain| &domain["name"]).collect();
        assert_eq!(names, ["Top", "topics", "os", "kernel"]);
        assert_eq!(snapshot["links"], json!([[1, 2], [2, 3], [3, 4]]));
        assert_eq!((&domains[1]["x"], &domains[1]["y"]), (&json!(10.0), &json!(20.0)));

        let shallow = ask(&mut map, "import", json!({ "folder": topics, "depth": 0 }))?;
        assert_eq!(shallow["domains"].as_array().map(Vec::len), Some(5));
        assert!(ask(&mut map, "import", json!({ "folder": "/no/such" })).is_err());
        Ok(())
    }

    #[test]
    fn a_started_session_joins_its_domain_before_the_agent_stores_it() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut map = map(folder.path())?;
        let top = map.add_domain("Top", None)?;
        let work = folder.path().to_str().context("folder name")?;

        let plan = map.plan_start(top, Agent::Claude, work, None, None, None)?;
        let (key, args) = (plan.key.clone(), plan.launch.args.clone());
        map.record_start(top, plan, PANE, None)?;
        let snapshot = snapshot(&map)?;

        assert_eq!(args, ["--session-id", key.id.as_str(), "--permission-mode", "auto"]);
        let started = &snapshot["sessions"][0];
        assert_eq!((&started["id"], &started["title"]), (&json!(key.id), &json!("New session")));
        assert_eq!(started["domains"], json!([1]));
        assert_eq!(
            snapshot["domains"][0]["sessions"],
            json!([{ "agent": "claude", "id": key.id }])
        );
        assert_eq!(snapshot["missing"], json!([]));
        assert_eq!(snapshot["last_folder"], json!(folder::label(folder.path())));
        assert_eq!(snapshot["last_agent"], "claude");
        assert!(map.plan_start(DomainId::new(9), Agent::Claude, work, None, None, None).is_err());
        assert!(map.plan_start(top, Agent::Claude, "/no/such/folder", None, None, None).is_err());
        Ok(())
    }

    #[test]
    fn a_started_session_stays_only_if_the_agent_stored_it() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut map = map(folder.path())?;
        let top = map.add_domain("Top", None)?;
        let work = folder.path().to_str().context("folder name")?;
        let plan = map.plan_start(top, Agent::Claude, work, None, None, None)?;
        let used = plan.key.clone();
        map.record_start(top, plan, PaneId::new(1), None)?;
        let plan = map.plan_start(top, Agent::Claude, work, None, None, None)?;
        let unused = plan.key.clone();
        map.record_start(top, plan, PaneId::new(2), None)?;
        let line = json!({ "type": "ai-title", "aiTitle": "Used", "cwd": work });
        let transcript = folder.path().join(format!("projects/p/{}.jsonl", used.id));
        fs::write(transcript, line.to_string())?;

        map.settle(PaneId::new(1))?;
        map.settle(PaneId::new(2))?;
        let snapshot = snapshot(&map)?;

        let sessions = snapshot["sessions"].as_array().context("sessions")?;
        let assigned: Vec<_> =
            sessions.iter().filter(|session| session["domains"] == json!([1])).collect();
        assert_eq!(assigned.len(), 1);
        assert_eq!((&assigned[0]["id"], &assigned[0]["title"]), (&json!(used.id), &json!("Used")));
        assert!(sessions.iter().all(|session| session["id"] != json!(unused.id)));
        assert_eq!(snapshot["missing"], json!([]));
        assert_eq!(snapshot["domains"][0]["sessions"].as_array().map(Vec::len), Some(1));
        Ok(())
    }

    #[test]
    fn a_session_is_renamed_in_its_transcript_once_stored() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut map = map(folder.path())?;
        let key = json!({ "agent": "claude", "id": LISTED });

        let snapshot =
            ask(&mut map, "rename_session", json!({ "session": key, "title": "Named" }))?;

        let sessions = snapshot["sessions"].as_array().context("sessions")?;
        let named = sessions.iter().find(|session| session["id"] == LISTED).context("named")?;
        assert_eq!(named["title"], "Named");
        let top = map.add_domain("Top", None)?;
        let work = folder.path().to_str().context("folder name")?;
        let plan = map.plan_start(top, Agent::Claude, work, None, None, None)?;
        let unstored = plan.key.clone();
        map.record_start(top, plan, PANE, None)?;
        let args = json!({ "session": unstored, "title": "Before its prompt" });
        let snapshot = ask(&mut map, "rename_session", args)?;
        assert_eq!(snapshot["sessions"][0]["title"], "Before its prompt");

        // Its first prompt stores it, and the name is written to it then.
        let line = json!({ "type": "user", "cwd": work, "message": { "content": "hello" } });
        let transcript = folder.path().join(format!("projects/p/{}.jsonl", unstored.id));
        fs::write(&transcript, format!("{line}\n"))?;
        let snapshot = ask(&mut map, "refresh", Value::Null)?;
        let stored = snapshot["sessions"]
            .as_array()
            .context("sessions")?
            .iter()
            .find(|session| session["id"] == json!(unstored.id))
            .context("stored")?;
        assert_eq!(stored["title"], "Before its prompt");
        assert!(fs::read_to_string(transcript)?.contains("custom-title"));

        Ok(())
    }

    #[test]
    fn a_codex_session_takes_the_id_codex_chose_once_listed() -> Result<()> {
        const EARLIER: &str = "01a1fcb0-7894-7840-8ee2-fbb77112253b";
        const CHOSEN: &str = "01a2168a-b66b-7a93-9f0c-0994edc8ba9b";
        const ELSEWHERE: &str = "01a2167c-bd4a-7d50-ac32-77a78ca5647d";
        let folder = tempfile::tempdir()?;
        let mut map = map(folder.path())?;
        let top = map.add_domain("Top", None)?;
        let work = fs::canonicalize(folder.path())?;
        let rollout = |id: &str, cwd: &Path| -> Result<()> {
            let day = folder.path().join("codex/sessions/2026/11/26");
            fs::create_dir_all(&day)?;
            let meta = json!({ "type": "session_meta", "payload": { "id": id, "cwd": cwd, "source": "cli" } });
            let prompt = json!({ "type": "response_item", "payload": {
                "type": "message", "role": "user", "content": [{ "text": "Hello" }],
            } });
            fs::write(
                day.join(format!("rollout-2026-11-26T10-00-00-{id}.jsonl")),
                format!("{meta}\n{prompt}\n"),
            )?;
            Ok(())
        };
        rollout(EARLIER, &work)?;

        let plan = map.plan_start(
            top,
            Agent::Codex,
            work.to_str().context("folder name")?,
            Some("Named"),
            None,
            None,
        )?;
        let given = plan.key.clone();
        assert!(plan.launch.args == ["--approve-for-me"] && given.id.starts_with(STAND_IN));
        map.record_start(top, plan, PANE, Some("Named"))?;
        assert_eq!(snapshot(&map)?["waiting"], json!([given]));
        rollout(ELSEWHERE, Path::new("/elsewhere"))?;
        rollout(CHOSEN, &work)?;
        let snapshot = ask(&mut map, "refresh", Value::Null)?;

        let chosen = json!({ "agent": "codex", "id": CHOSEN });
        assert_eq!(snapshot["replaced"], json!([[given, chosen]]));
        assert_eq!(snapshot["waiting"], json!([]));
        assert_eq!(snapshot["domains"][0]["sessions"], json!([chosen]));
        let sessions = snapshot["sessions"].as_array().context("sessions")?;
        let named = sessions.iter().find(|session| session["id"] == CHOSEN).context("chosen")?;
        assert_eq!(named["title"], "Named");
        assert!(sessions.iter().all(|session| session["id"] != json!(given.id)));
        assert_eq!(snapshot["last_agent"], "codex");
        Ok(())
    }

    #[test]
    fn a_second_new_session_in_a_waiting_folder_is_refused() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut map = map(folder.path())?;
        let top = map.add_domain("Top", None)?;
        let work = fs::canonicalize(folder.path())?;
        let work = work.to_str().context("folder name")?;
        let plan = map.plan_start(top, Agent::Codex, work, None, None, None)?;
        map.record_start(top, plan, PANE, None)?;

        let refused = map.plan_start(top, Agent::Codex, work, None, None, None);

        assert!(refused.is_err_and(|error| error.to_string().contains("first prompt")));
        assert!(map.plan_start(top, Agent::Antigravity, work, None, None, None).is_ok());
        assert!(map.plan_start(top, Agent::Claude, work, None, None, None).is_ok());
        Ok(())
    }

    #[test]
    fn an_agent_whose_records_cannot_be_read_leaves_the_others_listed() -> Result<()> {
        let folder = tempfile::tempdir()?;
        fs::create_dir_all(folder.path().join("antigravity"))?;
        fs::write(folder.path().join("antigravity/conversation_summaries.db"), "not a database")?;

        let map = map(folder.path())?;

        let sessions = snapshot(&map)?["sessions"].as_array().map(Vec::len);
        assert_eq!(sessions, Some(2));
        Ok(())
    }

    #[test]
    fn a_session_an_earlier_run_never_saw_stored_is_dropped() -> Result<()> {
        // One whose agent had chosen its ID, and one Deck named, as Claude Code takes.
        let folder = tempfile::tempdir()?;
        let mut earlier = map(folder.path())?;
        let top = earlier.add_domain("Top", None)?;
        let work = fs::canonicalize(folder.path())?;
        let plan = earlier.plan_start(
            top,
            Agent::Codex,
            work.to_str().context("folder name")?,
            None,
            None,
            None,
        )?;
        earlier.record_start(top, plan, PANE, None)?;
        earlier.identify(PANE, "019ad5e2-0000-7000-8000-000000000000")?;
        let folder_name = work.to_str().context("folder name")?;
        let plan = earlier.plan_start(top, Agent::Claude, folder_name, None, None, None)?;
        earlier.record_start(top, plan, PaneId::new(8), None)?;
        earlier.store.assign(top, &SessionKey { agent: Agent::Claude, id: LISTED.into() })?;
        drop(earlier);

        // The next run opens the same store.
        let mut map = map(folder.path())?;
        assert_eq!(snapshot(&map)?["missing"].as_array().map(Vec::len), Some(2));
        map.forget_unstored()?;

        let snapshot = snapshot(&map)?;
        assert_eq!(snapshot["missing"], json!([]));
        assert_eq!(
            snapshot["domains"][0]["sessions"],
            json!([{ "agent": "claude", "id": LISTED }])
        );
        Ok(())
    }

    #[test]
    fn open_panes_come_back_in_the_snapshot() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut map = map(folder.path())?;
        let panes = json!({
            "open": [
                { "kind": "session", "session": { "agent": "claude", "id": LISTED } },
                { "kind": "shell", "folder": "~", "name": "Logs" },
            ],
            "layout": { "dir": "column", "items": [0, 1], "sizes": [0.7, 0.3] },
        });

        let snapshot = ask(&mut map, "keep_panes", json!({ "panes": panes }))?;

        assert_eq!(snapshot["panes"], panes);
        Ok(())
    }

    #[test]
    fn a_refused_request_reports_why_and_changes_nothing() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut map = map(folder.path())?;
        ask(&mut map, "add_domain", json!({ "name": "Top" }))?;
        ask(&mut map, "add_domain", json!({ "name": "Small", "parent": 1 }))?;

        let refused = ask(&mut map, "link", json!({ "parent": 2, "child": 1 }));

        assert!(refused.is_err_and(|error| error.to_string().contains("loop")));
        assert_eq!(snapshot(&map)?["links"], json!([[1, 2]]));
        assert!(ask(&mut map, "explode", json!({})).is_err());
        Ok(())
    }
    #[test]
    fn a_session_started_on_a_host_is_kept_by_deck_until_it_leaves_its_last_domain() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut map = map(folder.path())?;
        let top = map.add_domain("System", None)?;
        let host = Host { name: "lab".into(), address: "me@lab".into(), ..Host::default() };

        // Only Claude Code takes the ID Deck chooses, which is all Deck can follow there.
        assert!(map.plan_start(top, Agent::Codex, "~/work", None, Some(&host), None).is_err());
        let plan =
            map.plan_start(top, Agent::Claude, "~/work", Some("Kernel"), Some(&host), None)?;
        assert!(plan.launch.args.iter().any(|arg| arg == "me@lab"));
        let key = plan.key.clone();
        map.record_start(top, plan, PANE, Some("Kernel"))?;
        // Closing its pane leaves it be, though Claude Code on this machine never lists it.
        map.settle(PANE)?;

        let snapshot = map.snapshot()?;
        let kept =
            snapshot.sessions.iter().find(|session| session.key == key).context("not listed")?;
        assert_eq!((kept.title.as_str(), kept.host.as_deref()), ("Kernel", Some("lab")));
        assert_eq!((kept.folder.as_deref(), kept.domains.as_slice()), (Some("~/work"), &[top][..]));
        assert!(snapshot.missing.is_empty());

        // The host's own title is taken until the person names the session in Deck.
        map.retitle(&key, "Fix the scheduler", false)?;
        assert_eq!(
            map.session(&key).map(|session| session.title.as_str()),
            Some("Fix the scheduler")
        );
        map.handle(Request::RenameSession { session: key.clone(), title: "Mine".into() })?;
        map.retitle(&key, "Fix the scheduler", false)?;
        assert_eq!(map.session(&key).map(|session| session.title.as_str()), Some("Mine"));

        let after = map.handle(Request::Unassign { domain: top, session: key.clone() })?;
        assert!(after.sessions.iter().all(|session| session.key != key));
        assert!(map.store.kept_sessions()?.is_empty());
        Ok(())
    }

    #[test]
    fn a_session_of_an_agent_named_in_settings_is_kept_by_deck_once_the_agent_tells_its_id()
    -> Result<()> {
        let folder = tempfile::tempdir()?;
        let mut map = map(folder.path())?;
        let top = map.add_domain("Tools", None)?;
        let work = folder.path().to_str().context("folder name")?;
        assert!(map.plan_start(top, Agent::Acp, work, None, None, Some("OpenCode")).is_err());
        let named = json!([{ "name": " OpenCode ", "command": "opencode acp" }]);
        let snapshot = ask(&mut map, "set_agents", json!({ "agents": named }))?;
        assert_eq!(snapshot["agents"], json!([{ "name": "OpenCode", "command": "opencode acp" }]));

        let plan = map.plan_start(top, Agent::Acp, work, None, None, Some("OpenCode"))?;
        assert_eq!(plan.launch.args, ["-c", "opencode acp"]);
        let given = plan.key.clone();
        map.record_start(top, plan, PANE, None)?;
        let key = map.identify(PANE, "ses_1")?.context("no ID taken")?;
        assert_eq!((key.agent, key.id.as_str()), (Agent::Acp, "ses_1"));
        // It stays when its pane closes, takes the title its agent gives, and goes with its last domain.
        map.settle(PANE)?;
        map.retitle(&key, "Fix the build", false)?;
        let snapshot = map.snapshot()?;
        let kept =
            snapshot.sessions.iter().find(|session| session.key == key).context("not listed")?;
        assert_eq!((kept.title.as_str(), kept.acp.as_deref()), ("Fix the build", Some("OpenCode")));
        assert_eq!(
            (kept.domains.as_slice(), snapshot.replaced.as_slice()),
            (&[top][..], &[(given, key.clone())][..])
        );
        map.handle(Request::Unassign { domain: top, session: key })?;
        assert!(map.store.kept_sessions()?.is_empty());
        Ok(())
    }
}
