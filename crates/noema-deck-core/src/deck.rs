//! One running Deck: the map, the shell panes and the machine's activity,
//! shared by every window and connection.

use std::{collections::HashMap, env, path::Path, sync::Arc, thread, time::Duration};

use anyhow::{Context, Result};
use parking_lot::Mutex;

use crate::{
    agent::{self, Agent, Homes},
    files::{self, Written},
    folder, host,
    map::{self, Map, Snapshot},
    monitor::{self, Monitor, Sample},
    pane::{self, Kind, PaneId, Panes, login_environment},
    search::{Hit, Query, Texts},
    session::{Session, SessionKey},
    store,
    usage::{Asker, Ledger, LimitsRequest, Plan, Report},
};

/// How long a read waits for a pane's output before answering with none.
const READ_WAIT: Duration = Duration::from_secs(20);

pub struct Deck {
    map: Arc<Mutex<Map>>,
    panes: Panes,
    usage: Arc<Mutex<Ledger>>,
    asker: Arc<Asker>,
    /// What was said in the sessions, read when first searched.
    texts: Mutex<Texts>,
    /// Set up when the machine's activity is first asked for.
    monitor: Mutex<Option<Monitor>>,
    /// The panes that run a session on a host, each with its session, whose
    /// title on the host is read again when the pane closes.
    on_hosts: Mutex<HashMap<PaneId, SessionKey>>,
    /// The hosts whose activity was asked for, each with its last reading.
    watched: Mutex<HashMap<String, Arc<Mutex<host::monitor::Watch>>>>,
    /// The files each session's agent wrote, read when first asked for.
    written: Mutex<Written>,
}

impl Deck {
    /// Opens the store at `store`, or the per-user one, beside the agents' own
    /// sessions.
    pub fn open(store: Option<&Path>) -> Result<Self> {
        // Asking the login shell for its environment can take a second, so it
        // is asked now and not when the first pane opens.
        thread::spawn(login_environment);
        // So is reading every installed font, for Settings.
        thread::spawn(crate::fonts::installed);
        let store = store.map_or_else(store::default_path, |store| Ok(store.to_owned()))?;
        let mut map = Map::open(&store, Homes::find()?)?;
        map.forget_stand_ins()?;
        let deck = Self {
            map: Arc::new(Mutex::new(map)),
            // Keepers are this very program, started again to keep one pane.
            panes: Panes::new(store.with_file_name("keep"), env::current_exe()?),
            usage: Arc::default(),
            asker: Arc::new(Asker::keeping(store.with_file_name("limits.json"))),
            texts: Mutex::default(),
            monitor: Mutex::default(),
            on_hosts: Mutex::default(),
            watched: Mutex::default(),
            written: Mutex::default(),
        };
        // So Settings opens on figures at hand: the agents' records are read,
        // and the agents asked for their limits, while nobody is waiting.
        let (homes, usage, asker) =
            (deck.map.lock().homes().clone(), Arc::clone(&deck.usage), Arc::clone(&deck.asker));
        thread::spawn(move || {
            let _ = usage.lock().report(&homes);
            asker.plans(&homes, true);
        });
        Ok(deck)
    }

    /// Answers a request about the map.
    pub fn map(&self, request: map::Request) -> Result<Snapshot> {
        self.map.lock().handle(request)
    }

    /// The tokens the agents used. The first answer reads every record, so the
    /// map is held only long enough to learn where the records are.
    pub fn usage(&self) -> Result<Report> {
        let homes = self.map.lock().homes().clone();
        self.usage.lock().report(&homes)
    }

    /// Each agent's plan limits, in the agents' order, or one agent's. With
    /// `ask`, Claude Code and Antigravity are asked first, unless they were
    /// lately, which takes each a few seconds.
    pub fn limits(&self, request: LimitsRequest) -> Result<Vec<Plan>> {
        let homes = self.map.lock().homes().clone();
        let codex = || self.usage.lock().codex_plan(&homes);
        Ok(match request.agent {
            Some(Agent::Claude) => vec![self.asker.claude(request.ask)],
            Some(Agent::Codex) => vec![codex()?],
            Some(Agent::Antigravity) => vec![self.asker.antigravity(&homes, request.ask)],
            None => {
                let [claude, antigravity] = self.asker.plans(&homes, request.ask);
                vec![claude, codex()?, antigravity]
            }
        })
    }

    /// The sessions in which the query's text was said, of every session the
    /// agents keep. The first search reads every record, as the first count of
    /// tokens does, and a query with no text only does that reading.
    pub fn search(&self, query: &Query) -> Result<Vec<Hit>> {
        let homes = self.map.lock().homes().clone();
        self.texts.lock().find(&homes, &query.text)
    }

    /// What the machine is doing now, and what each open pane's processes add
    /// up to, or what a host reached over SSH is doing. Readings of a machine
    /// are taken one at a time, each covering the time since the last.
    pub fn monitor(&self, request: &monitor::Request) -> Result<Sample> {
        if let Some(name) = &request.host {
            let host = self.map.lock().host(name)?;
            // The table is held only to find the host's readings, never while it is read.
            let watch = Arc::clone(self.watched.lock().entry(name.clone()).or_default());
            return watch.lock().sample(&host);
        }
        let panes = self.panes.processes();
        let mut monitor = self.monitor.lock();
        let monitor = match &mut *monitor {
            Some(monitor) => monitor,
            unset => unset.insert(Monitor::new()?),
        };
        monitor.sample(&panes)
    }

    /// Answers a request about files: a folder's entries, a file to open or
    /// save, a repository's changes and a changed file's text before. The map
    /// is held only to learn where a session's records are.
    pub fn files(&self, request: files::Request) -> Result<files::Reply> {
        files::handle(request, |session| {
            let (records, folder) = self.map.lock().records(session)?;
            self.written.lock().files(session, &records, folder.as_deref())
        })
    }

    /// Answers a request about a pane. The map is held only for a moment
    /// around opening and closing, so a waiting read never holds up the map.
    pub fn pane(&self, request: pane::Request) -> Result<pane::Reply> {
        let mut reply = pane::Reply::default();
        match request {
            pane::Request::Open { session, rows, cols, light, keeper } => {
                self.resume(session, (rows, cols), light, keeper, &mut reply)?;
            }
            pane::Request::Start { domain, agent, folder, name, host, rows, cols, light } => {
                let (mut plan, host) = {
                    let mut map = self.map.lock();
                    let host = host.map(|name| map.host(&name)).transpose()?;
                    (map.plan_start(domain, agent, &folder, name.as_deref(), host.as_ref())?, host)
                };
                // A person's own theme is read from this machine's settings, which a host does not share.
                if host.is_none() {
                    plan.launch = agent::for_pane(agent, plan.launch, light);
                }
                reply.note = host.as_ref().and_then(host::sign_in);
                let (pane, keeper) =
                    self.panes.open(&plan.launch, login_environment(), rows, cols, Kind::Agent)?;
                let key = plan.key.clone();
                if host.is_some() {
                    self.on_hosts.lock().insert(pane, key.clone());
                }
                let recorded = self.map.lock().record_start(domain, plan, pane, name.as_deref());
                if recorded.is_err() {
                    self.panes.close(pane);
                }
                recorded?;
                opened_in(&mut reply, (pane, keeper));
                reply.session = Some(key);
            }
            pane::Request::Shell { folder, beside, host, rows, cols, keeper } => {
                if let Some(name) = host {
                    self.shell_on(&name, &folder, (rows, cols), keeper, &mut reply)?;
                } else if self.found(keeper, rows, cols, &mut reply)? {
                    let pane = reply.pane.context("A pane was found with no number")?;
                    reply.folder = Some(folder::label(&self.panes.folder(pane)?));
                } else {
                    let working = beside.and_then(|pane| self.panes.folder(pane).ok());
                    let launch =
                        pane::shell(&working.unwrap_or_else(|| folder::from_label(&folder)))?;
                    // A login shell makes its environment from its profile, as
                    // in a terminal app. Given what the profile already made, it
                    // would search every folder of `PATH` twice, in another order.
                    opened_in(&mut reply, self.panes.open(&launch, None, rows, cols, Kind::Shell)?);
                    reply.folder = Some(folder::label(&launch.folder));
                }
            }
            pane::Request::Read { pane } => {
                let (data, exited) = self.panes.read(pane, READ_WAIT)?;
                (reply.data, reply.exited) = (Some(data), Some(exited));
            }
            pane::Request::Write { pane, data } => self.panes.write(pane, data.as_bytes())?,
            pane::Request::Resize { pane, rows, cols } => self.panes.resize(pane, rows, cols)?,
            pane::Request::Close { pane } => {
                self.panes.close(pane);
                self.map.lock().settle(pane)?;
                if let Some(session) = self.on_hosts.lock().remove(&pane) {
                    self.follow_title(session);
                }
            }
            pane::Request::Locate { pane, paths } => {
                let found = self.panes.locate(pane, &paths)?;
                let found =
                    found.into_iter().map(|path| path.map(|path| path.display().to_string()));
                reply.paths = Some(found.collect());
            }
            pane::Request::Follow { pane, link } => self.panes.follow(pane, &link)?,
            pane::Request::Folder { pane } => {
                reply.folder = Some(self.panes.folder(pane)?.display().to_string());
            }
        }
        Ok(reply)
    }

    /// Answers a request about the hosts reached over SSH. The map is held
    /// only to learn which hosts there are, never while one is reached.
    pub fn hosts(&self, request: host::Request) -> Result<host::Reply> {
        let named = |name: &str| self.map.lock().host(name);
        Ok(match request {
            // With no connection open anywhere, no host needs asking.
            host::Request::Status if !host::any_open() => {
                host::Reply { connected: Some(Vec::new()), ..host::Reply::default() }
            }
            host::Request::Status => {
                let mut hosts = self.map.lock().hosts()?;
                hosts.retain(|host| !host.hidden);
                // Each is asked of its own `ssh`, all at once.
                let open = thread::scope(|scope| {
                    let asked: Vec<_> =
                        hosts.iter().map(|host| scope.spawn(|| host::connected(host))).collect();
                    asked.into_iter().map(|asked| asked.join().unwrap_or(false)).collect::<Vec<_>>()
                });
                let connected = hosts
                    .into_iter()
                    .zip(open)
                    .filter_map(|(host, open)| open.then_some(host.name));
                host::Reply { connected: Some(connected.collect()), ..host::Reply::default() }
            }
            host::Request::Probe { host } => {
                host::Reply { probe: Some(host::probe(&named(&host)?)), ..host::Reply::default() }
            }
            host::Request::Disconnect { host } => {
                host::disconnect(&named(&host)?);
                host::Reply::default()
            }
        })
    }

    /// Opens a session in a new pane, or finds the pane that still runs it:
    /// with its agent on this machine, or on the host Deck started it on.
    fn resume(
        &self,
        session: SessionKey,
        (rows, cols): (u16, u16),
        light: bool,
        keeper: Option<String>,
        reply: &mut pane::Reply,
    ) -> Result<()> {
        let on_host =
            self.map.lock().session(&session).is_some_and(|session| session.host.is_some());
        if on_host {
            // The host's own title for it may be newer than Deck's.
            self.follow_title(session.clone());
        }
        if !self.found(keeper, rows, cols, reply)? {
            let (launch, host) = {
                let map = self.map.lock();
                let session = map.session(&session).context("That session is no longer listed")?;
                match &session.host {
                    Some(name) => {
                        let host = map.host(name)?;
                        (resume_on(&host, session)?, Some(host))
                    }
                    None => {
                        (agent::for_pane(session.key.agent, agent::open(session)?, light), None)
                    }
                }
            };
            reply.note = host.as_ref().and_then(host::sign_in);
            opened_in(
                reply,
                self.panes.open(&launch, login_environment(), rows, cols, Kind::Agent)?,
            );
        }
        if let (true, Some(pane)) = (on_host, reply.pane) {
            self.on_hosts.lock().insert(pane, session);
        }
        Ok(())
    }

    /// Opens a shell on the host called `name`, in `folder` there. Its keeper
    /// may still hold the connection, and else `ssh` opens it again.
    fn shell_on(
        &self,
        name: &str,
        folder: &str,
        (rows, cols): (u16, u16),
        keeper: Option<String>,
        reply: &mut pane::Reply,
    ) -> Result<()> {
        let host = self.map.lock().host(name)?;
        let folder = host.folder_for(folder);
        if !self.found(keeper, rows, cols, reply)? {
            let launch = host::shell(&host, folder)?;
            reply.note = host::sign_in(&host);
            opened_in(
                reply,
                self.panes.open(&launch, login_environment(), rows, cols, Kind::Shell)?,
            );
        }
        reply.folder = Some(folder.unwrap_or("~").into());
        Ok(())
    }

    /// Asks a session's host, in the background, for the title it keeps for
    /// the session, and takes it into Deck's own record. The next snapshot
    /// shows it.
    fn follow_title(&self, key: SessionKey) {
        let map = Arc::clone(&self.map);
        thread::spawn(move || {
            let host = {
                let map = map.lock();
                let name = map.session(&key).and_then(|session| session.host.clone());
                name.and_then(|name| map.host(&name).ok())
            };
            let Some(host) = host else { return };
            if let Ok(Some(title)) = host::claude_title(&host, &key.id) {
                let _ = map.lock().retitle(&key, &title, false);
            }
        });
    }

    /// Finds a pane's keeper again, if one is named and is still there, and
    /// answers with the pane and what its program printed, as kept.
    fn found(
        &self,
        keeper: Option<String>,
        rows: u16,
        cols: u16,
        reply: &mut pane::Reply,
    ) -> Result<bool> {
        let Some(name) = keeper else { return Ok(false) };
        let Some((pane, kept)) = self.panes.attach(&name, rows, cols)? else { return Ok(false) };
        (reply.pane, reply.keeper, reply.data) = (Some(pane), Some(name), Some(kept));
        Ok(true)
    }
}

/// The command that reopens `session`, which Deck started on `host`, in
/// Claude Code's own interface there.
fn resume_on(host: &host::Host, session: &Session) -> Result<agent::Launch> {
    let folder = session.folder.as_deref().and_then(Path::to_str).unwrap_or("~");
    let mut command = vec![agent::claude::program()];
    command.extend(agent::claude::resume_args(&session.key.id));
    host::running(host, folder, &command)
}

/// Answers with a new pane and its keeper's name.
fn opened_in(reply: &mut pane::Reply, (pane, keeper): (PaneId, String)) {
    (reply.pane, reply.keeper) = (Some(pane), Some(keeper));
}
