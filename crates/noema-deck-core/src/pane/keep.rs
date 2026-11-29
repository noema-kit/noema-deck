//! A pane's keeper: a process of its own that runs the pane's program on a
//! pseudoterminal, so the program outlives Deck, as iTerm2's session servers
//! and `dtach` let a shell outlive its terminal. Deck talks to it over a
//! socket. While Deck is away, the keeper reads all the program prints, so the
//! program never waits, and keeps the end of it for Deck to draw again. It
//! stops the program once that is done: an agent when it reports being done
//! or falls quiet, a shell when it is back at its prompt.

use std::{
    collections::VecDeque,
    env,
    ffi::OsString,
    fs,
    io::{self, Read, Write},
    net::Shutdown,
    os::unix::net::{UnixListener, UnixStream},
    path::{Path, PathBuf},
    process,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow};
use parking_lot::Mutex;
use portable_pty::{CommandBuilder, MasterPty, native_pty_system};

use super::{size, wire};

/// The argument that starts one of Deck's programs as a keeper.
pub const FLAG: &str = "--keep";
/// The start of what the program printed, kept whole: it sets the terminal up.
const HEAD: usize = 64 << 10;
/// The end of what it printed, kept so Deck can draw its screen again.
const TAIL: usize = 4 << 20;
/// How long an agent that reports nothing may print nothing, while Deck is
/// away, before it counts as done.
const QUIET: Duration = Duration::from_mins(1);
/// How long one that reports working may print nothing before it counts as stuck.
const STUCK: Duration = Duration::from_mins(10);
/// How long Deck may take to connect before it counts as away.
const FIRST: Duration = Duration::from_secs(30);
/// How long the keeper waits for the last of the output once the program has
/// ended, and for a program it stopped to end.
const GRACE: Duration = Duration::from_secs(1);
const STOPPING: Duration = Duration::from_secs(5);
const TICK: Duration = Duration::from_millis(50);

/// What a pane runs, which tells when the program is done while Deck is away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Done when it reports being idle, done or failed, or when it reports
    /// nothing and has fallen quiet. One waiting for the person waits on.
    Agent,
    /// Done when it has the terminal back, at its prompt.
    Shell,
}

impl Kind {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Shell => "shell",
        }
    }

    fn named(name: &str) -> Option<Self> {
        [Self::Agent, Self::Shell].into_iter().find(|kind| kind.name() == name)
    }
}

/// Runs this program as a keeper, and ends it, if it was started as one.
/// Each of Deck's programs asks first.
pub fn run_if_asked() {
    let mut args = env::args_os().skip(1);
    if args.next().is_none_or(|first| first != FLAG) {
        return;
    }
    if let Err(error) = keep_from(args) {
        // Deck shows this when the keeper ends before it listens.
        eprintln!("{error:#}");
        process::exit(1);
    }
    process::exit(0);
}

/// Keeps what the arguments after [`FLAG`] name: the socket, the kind, the
/// rows and columns, the folder, then the program and its arguments.
fn keep_from(mut args: impl Iterator<Item = OsString>) -> Result<()> {
    let mut next = |what: &str| args.next().with_context(|| format!("No {what} to keep"));
    let number = |text: OsString| text.to_str().and_then(|text| text.parse().ok());
    let socket = PathBuf::from(next("socket")?);
    let kind = next("kind")?.to_str().and_then(Kind::named).context("No such kind of pane")?;
    let rows = number(next("rows")?).context("Rows must be a number")?;
    let cols = number(next("columns")?).context("Columns must be a number")?;
    let folder = next("folder")?;
    let mut command = CommandBuilder::new(next("program")?);
    command.args(args);
    command.cwd(folder);
    keep(&socket, kind, rows, cols, command)
}

/// Runs `command` on a new pseudoterminal of `rows` and `cols`, and serves it
/// on `socket` until it ends.
pub fn keep(
    socket: &Path,
    kind: Kind,
    rows: u16,
    cols: u16,
    command: CommandBuilder,
) -> Result<()> {
    let folder = command.get_cwd().map(PathBuf::from).unwrap_or_default();
    let program = command.get_argv().first().map(|program| program.to_string_lossy().into_owned());
    let pair = native_pty_system().openpty(size(rows, cols)).map_err(|error| anyhow!(error))?;
    let mut child =
        pair.slave.spawn_command(command).map_err(|error| anyhow!(error)).with_context(|| {
            format!("Run `{}` in {}", program.unwrap_or_default(), folder.display())
        })?;
    drop(pair.slave);
    let listener =
        UnixListener::bind(socket).with_context(|| format!("Listen on {}", socket.display()))?;
    listener.set_nonblocking(true)?;

    let pid = child.process_id();
    let mut hello = pid.unwrap_or(0).to_le_bytes().to_vec();
    hello.extend_from_slice(folder.as_os_str().as_encoded_bytes());
    let kept = Arc::new(Kept::new(hello));
    let mut reader = pair.master.try_clone_reader().map_err(|error| anyhow!(error))?;
    let mut writer = pair.master.take_writer().map_err(|error| anyhow!(error))?;
    // What is typed waits its turn here, so a program that stops reading
    // holds up neither a new size nor the word to stop.
    let (input, typed) = mpsc::channel::<Vec<u8>>();
    thread::spawn(move || {
        for data in typed {
            if writer.write_all(&data).is_err() {
                break;
            }
        }
    });
    let terminal =
        Arc::new(Terminal { input, master: Mutex::new(pair.master), stop: AtomicBool::new(false) });
    let drained = Arc::new(AtomicBool::new(false));
    thread::spawn({
        let (kept, drained) = (Arc::clone(&kept), Arc::clone(&drained));
        move || {
            let mut chunk = [0; 8192];
            while let Ok(count @ 1..) = reader.read(&mut chunk) {
                kept.printed(&chunk[..count]);
            }
            drained.store(true, Ordering::Relaxed);
        }
    });
    let ended = Arc::new(AtomicBool::new(false));
    let mut killer = child.clone_killer();
    thread::spawn({
        let ended = Arc::clone(&ended);
        move || {
            let _ = child.wait();
            ended.store(true, Ordering::Relaxed);
        }
    });

    let (mut ended_at, mut stopped_at) = (None, None);
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = kept.attach(stream, &terminal);
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(_) => {}
        }
        if ended.load(Ordering::Relaxed) {
            let at = *ended_at.get_or_insert_with(Instant::now);
            // Something it started can hold the terminal open after it has gone.
            if drained.load(Ordering::Relaxed) || at.elapsed() > GRACE {
                break;
            }
        } else if let Some(at) = stopped_at {
            // A program deaf to the hangup hears it again as the terminal closes.
            if Instant::now().duration_since(at) > STOPPING {
                break;
            }
        } else if terminal.stop.load(Ordering::Relaxed) || kept.done(kind, pid, &terminal) {
            stopped_at = Some(Instant::now());
            let _ = killer.kill();
        }
        thread::sleep(TICK);
    }
    let _ = fs::remove_file(socket);
    kept.let_go();
    Ok(())
}

/// The keeper's end of the pseudoterminal.
struct Terminal {
    master: Mutex<Box<dyn MasterPty + Send>>,
    input: Sender<Vec<u8>>,
    /// Deck asked for the program to stop.
    stop: AtomicBool,
}

impl Terminal {
    /// Does what a frame from Deck asks.
    fn take(&self, kind: u8, body: &[u8]) {
        match (kind, body) {
            (wire::INPUT, _) => {
                let _ = self.input.send(body.to_vec());
            }
            (wire::RESIZE, &[rows_low, rows_high, cols_low, cols_high]) => {
                let (rows, cols) = (
                    u16::from_le_bytes([rows_low, rows_high]),
                    u16::from_le_bytes([cols_low, cols_high]),
                );
                let _ = self.master.lock().resize(size(rows, cols));
            }
            (wire::STOP, _) => self.stop.store(true, Ordering::Relaxed),
            _ => {}
        }
    }
}

/// What the keeper holds of the program, and the connection Deck holds.
struct Kept {
    /// The first frame each connection gets.
    hello: Vec<u8>,
    state: Mutex<State>,
}

struct State {
    log: Log,
    reports: Reports,
    /// When the program last printed.
    heard: Instant,
    /// Deck's connection, numbered so that one replaced by a newer one leaves
    /// the newer be when it goes.
    client: Option<(u64, UnixStream)>,
    connections: u64,
    started: Instant,
}

impl Kept {
    fn new(hello: Vec<u8>) -> Self {
        let state = State {
            log: Log::default(),
            reports: Reports::default(),
            heard: Instant::now(),
            client: None,
            connections: 0,
            started: Instant::now(),
        };
        Self { hello, state: Mutex::new(state) }
    }

    fn printed(&self, bytes: &[u8]) {
        let mut state = self.state.lock();
        state.log.push(bytes);
        state.reports.feed(bytes);
        state.heard = Instant::now();
        if let Some((_, client)) = &mut state.client
            && wire::write(client, wire::OUTPUT, bytes).is_err()
        {
            state.client = None;
        }
    }

    /// Takes a connection from Deck in place of any earlier one, sends it all
    /// that was kept, then does what it asks until it goes.
    fn attach(self: &Arc<Self>, stream: UnixStream, terminal: &Arc<Terminal>) -> io::Result<()> {
        // An accepted socket can take on the listener's not waiting.
        stream.set_nonblocking(false)?;
        let mut listening = stream.try_clone()?;
        let mut writing = stream;
        let mut state = self.state.lock();
        if let Some((_, earlier)) = state.client.take() {
            let _ = earlier.shutdown(Shutdown::Both);
        }
        wire::write(&mut writing, wire::HELLO, &self.hello)?;
        for part in state.log.replay().chunks(1 << 20) {
            wire::write(&mut writing, wire::OUTPUT, part)?;
        }
        wire::write(&mut writing, wire::LIVE, &[])?;
        state.connections += 1;
        let number = state.connections;
        state.client = Some((number, writing));
        drop(state);
        let (kept, terminal) = (Arc::clone(self), Arc::clone(terminal));
        thread::spawn(move || {
            while let Ok((kind, body)) = wire::read(&mut listening) {
                terminal.take(kind, &body);
            }
            let mut state = kept.state.lock();
            if state.client.as_ref().is_some_and(|(current, _)| *current == number) {
                state.client = None;
            }
        });
        Ok(())
    }

    fn let_go(&self) {
        if let Some((_, client)) = self.state.lock().client.take() {
            let _ = client.shutdown(Shutdown::Both);
        }
    }

    /// Whether the program is done while Deck is away, so it can stop.
    fn done(&self, kind: Kind, pid: Option<u32>, terminal: &Terminal) -> bool {
        let state = self.state.lock();
        // Deck connects a moment after the program starts.
        let waited = state.connections > 0 || state.started.elapsed() > FIRST;
        if state.client.is_some() || !waited {
            return false;
        }
        let quiet = state.heard.elapsed();
        match kind {
            Kind::Shell => {
                let leader = terminal.master.lock().process_group_leader();
                leader.is_none_or(|leader| u32::try_from(leader).ok() == pid)
            }
            Kind::Agent => match state.reports.now() {
                Some(Doing::Blocked) => false,
                Some(Doing::Working) => quiet > STUCK,
                Some(Doing::Resting) => true,
                None => quiet > QUIET,
            },
        }
    }
}

/// What the program printed, as much as Deck needs to draw its screen again.
#[derive(Default)]
struct Log {
    head: Vec<u8>,
    tail: VecDeque<u8>,
}

impl Log {
    fn push(&mut self, bytes: &[u8]) {
        let whole = bytes.len().min(HEAD - self.head.len());
        self.head.extend_from_slice(&bytes[..whole]);
        self.tail.extend(&bytes[whole..]);
        let over = self.tail.len().saturating_sub(TAIL);
        self.tail.drain(..over);
    }

    fn replay(&self) -> Vec<u8> {
        self.head.iter().chain(&self.tail).copied().collect()
    }
}

/// What a program can say it is doing, in the order that matters.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Doing {
    /// Idle, done or failed.
    Resting,
    Working,
    /// Waiting for the person.
    Blocked,
}

/// What the program says it is doing by the Program Status Protocol (OSC
/// 7501), each record under its name, read as Deck's interface reads it.
#[derive(Default)]
struct Reports {
    /// The latest last.
    records: Vec<(String, Doing)>,
    /// Whether the program ever reported.
    heard: bool,
    /// The start of a report whose end is still to come.
    pending: Vec<u8>,
}

const REPORT: &[u8] = b"\x1b]7501;";
/// The longest report the protocol allows, in bytes, and the records kept.
const LONGEST_REPORT: usize = 4096;
const RECORDS: usize = 64;

impl Reports {
    fn feed(&mut self, bytes: &[u8]) {
        let mut text = std::mem::take(&mut self.pending);
        text.extend_from_slice(bytes);
        let mut from = 0;
        while let Some(at) = find(&text[from..], REPORT).map(|at| from + at) {
            let body = at + REPORT.len();
            let Some((end, after)) = terminator(&text[body..]) else {
                if text.len() - body <= LONGEST_REPORT {
                    self.pending = text[at..].to_vec();
                }
                return;
            };
            self.take(&text[body..body + end]);
            from = body + after;
        }
        // A report may start at the very end, cut short.
        let cut = (1..REPORT.len()).rev().find(|&length| text[from..].ends_with(&REPORT[..length]));
        self.pending = text[text.len() - cut.unwrap_or(0)..].to_vec();
    }

    /// Takes the body of one report, `key=value` pairs apart by colons.
    fn take(&mut self, body: &[u8]) {
        let Ok(body) = std::str::from_utf8(body) else { return };
        let pairs = body.split(':').filter_map(|pair| pair.split_once('='));
        let (mut id, mut state) = ("", "");
        for (key, value) in pairs {
            match key.trim() {
                "id" => id = value.trim(),
                "state" => state = value.trim(),
                _ => {}
            }
        }
        let doing = match state {
            "idle" | "done" | "error" => Doing::Resting,
            "working" => Doing::Working,
            "blocked" => Doing::Blocked,
            // Clearing a record clears those beneath it, and without a name clears all.
            "clear" => {
                let beneath = format!("{id}/");
                self.records.retain(|(name, _)| {
                    !(id.is_empty() || name == id || name.starts_with(&beneath))
                });
                self.heard = true;
                return;
            }
            _ => return,
        };
        self.heard = true;
        self.records.retain(|(name, _)| name != id);
        self.records.push((id.to_owned(), doing));
        if self.records.len() > RECORDS {
            self.records.remove(0);
        }
    }

    /// What matters most of what the program says, or `None` if it never said.
    fn now(&self) -> Option<Doing> {
        self.heard
            .then(|| self.records.iter().map(|(_, doing)| *doing).max().unwrap_or(Doing::Resting))
    }
}

fn find(text: &[u8], part: &[u8]) -> Option<usize> {
    text.windows(part.len()).position(|window| window == part)
}

/// Where a report's body ends and where what follows it starts: at a bell, or
/// at an escape and a backslash.
fn terminator(bytes: &[u8]) -> Option<(usize, usize)> {
    bytes.iter().enumerate().find_map(|(at, &byte)| match byte {
        0x07 => Some((at, at + 1)),
        0x1b if bytes.get(at + 1) == Some(&b'\\') => Some((at, at + 2)),
        _ => None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_are_read_across_reads_and_matter_in_order() {
        let mut reports = Reports::default();
        assert_eq!(reports.now(), None);
        reports.feed(b"text \x1b]7501;id=turn:state=work");
        reports.feed(b"ing\x1b\\ more \x1b]75");
        assert_eq!(reports.now(), Some(Doing::Working));
        reports.feed(b"01;id=turn/tool:state=blocked:kind=permission\x07");
        assert_eq!(reports.now(), Some(Doing::Blocked));
        reports.feed(b"\x1b]7501;id=turn:state=clear\x07");
        assert_eq!(reports.now(), Some(Doing::Resting));
        reports.feed(b"\x1b]7501;?\x1b\\\x1b]7501;state=done\x07");
        assert_eq!(reports.now(), Some(Doing::Resting));
    }

    #[test]
    fn the_log_keeps_its_start_and_its_end() {
        let mut log = Log::default();
        log.push(&vec![b'h'; HEAD - 1]);
        log.push(b"ab");
        log.push(&vec![b'm'; TAIL]);
        log.push(b"end");
        let replay = log.replay();
        assert_eq!(replay.len(), HEAD + TAIL);
        assert!(replay[..HEAD - 1].iter().all(|&byte| byte == b'h') && replay[HEAD - 1] == b'a');
        assert!(replay.ends_with(b"mmend"));
    }
}
