//! One running Deck: the map, the shell panes and the machine's activity,
//! shared by every window and connection.

use std::{env, path::Path, sync::Arc, thread, time::Duration};

use anyhow::{Context, Result};
use parking_lot::Mutex;

use crate::{
    agent::{self, Agent, Homes},
    files::{self, Written},
    folder,
    map::{self, Map, Snapshot},
    monitor::{Monitor, Sample},
    pane::{self, Kind, PaneId, Panes, login_environment},
    search::{Hit, Query, Texts},
    store,
    usage::{Asker, Ledger, LimitsRequest, Plan, Report},
};

/// How long a read waits for a pane's output before answering with none.
const READ_WAIT: Duration = Duration::from_secs(20);

pub struct Deck {
    map: Mutex<Map>,
    panes: Panes,
    usage: Arc<Mutex<Ledger>>,
    asker: Arc<Asker>,
    /// What was said in the sessions, read when first searched.
    texts: Mutex<Texts>,
    /// Set up when the machine's activity is first asked for.
    monitor: Mutex<Option<Monitor>>,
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
            map: Mutex::new(map),
            // Keepers are this very program, started again to keep one pane.
            panes: Panes::new(store.with_file_name("keep"), env::current_exe()?),
            usage: Arc::default(),
            asker: Arc::new(Asker::keeping(store.with_file_name("limits.json"))),
            texts: Mutex::default(),
            monitor: Mutex::default(),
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
    /// up to. Readings are taken one at a time, each covering the time since
    /// the last.
    pub fn monitor(&self) -> Result<Sample> {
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
                if !self.found(keeper, rows, cols, &mut reply)? {
                    let launch = {
                        let map = self.map.lock();
                        let session =
                            map.session(&session).context("That session is no longer listed")?;
                        agent::for_pane(session.key.agent, agent::open(session)?, light)
                    };
                    let opened =
                        self.panes.open(&launch, login_environment(), rows, cols, Kind::Agent)?;
                    opened_in(&mut reply, opened);
                }
            }
            pane::Request::Start { domain, agent, folder, name, rows, cols, light } => {
                let mut plan =
                    self.map.lock().plan_start(domain, agent, &folder, name.as_deref())?;
                plan.launch = agent::for_pane(agent, plan.launch, light);
                let (pane, keeper) =
                    self.panes.open(&plan.launch, login_environment(), rows, cols, Kind::Agent)?;
                let key = plan.key.clone();
                let recorded = self.map.lock().record_start(domain, plan, pane, name.as_deref());
                if recorded.is_err() {
                    self.panes.close(pane);
                }
                recorded?;
                opened_in(&mut reply, (pane, keeper));
                reply.session = Some(key);
            }
            pane::Request::Shell { folder, beside, rows, cols, keeper } => {
                if self.found(keeper, rows, cols, &mut reply)? {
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

/// Answers with a new pane and its keeper's name.
fn opened_in(reply: &mut pane::Reply, (pane, keeper): (PaneId, String)) {
    (reply.pane, reply.keeper) = (Some(pane), Some(keeper));
}
