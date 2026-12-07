//! A pane's keeper: a process of its own that runs the pane's program on a
//! pseudoterminal, so the program outlives Deck, as iTerm2's session servers
//! and `dtach` let a shell outlive its terminal. Deck talks to it over a
//! socket. While Deck is away, the keeper reads all the program prints, so the
//! program never waits, and keeps the end of it for Deck to draw again. It
//! stops the program once that is done: an agent when it reports being done
//! or falls quiet, a shell when it is back at its prompt. A program put in
//! the background runs on until it ends or is stopped.
//!
//! An agent in its structured mode speaks lines of JSON and wants no
//! terminal, so the keeper runs it on pipes, and passes on whole lines.

use std::{
    collections::VecDeque,
    env,
    ffi::OsString,
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::Shutdown,
    os::unix::{
        net::{UnixListener, UnixStream},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{self, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow};
use parking_lot::Mutex;
use portable_pty::{CommandBuilder, MasterPty, native_pty_system};
use serde::Deserialize;
use serde_json::value::RawValue;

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
    /// An agent in its structured mode, on pipes. Done once a turn has ended
    /// and nothing more was said to it. One that asks the person waits on.
    Chat,
}

impl Kind {
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::Shell => "shell",
            Self::Chat => "chat",
        }
    }

    fn named(name: &str) -> Option<Self> {
        [Self::Agent, Self::Shell, Self::Chat].into_iter().find(|kind| kind.name() == name)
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

/// Runs `command` and serves it on `socket` until it ends: on a new
/// pseudoterminal of `rows` and `cols`, or a chat on pipes.
pub fn keep(
    socket: &Path,
    kind: Kind,
    rows: u16,
    cols: u16,
    command: CommandBuilder,
) -> Result<()> {
    let folder = command.get_cwd().map(PathBuf::from).unwrap_or_default();
    let program = command.get_argv().first().map(|program| program.to_string_lossy().into_owned());
    let running =
        if kind == Kind::Chat { on_pipes(&command) } else { on_terminal(command, rows, cols) };
    let Running { pid, readers, mut writer, master, wait, mut stop } =
        running.with_context(|| {
            format!("Run `{}` in {}", program.unwrap_or_default(), folder.display())
        })?;
    let listener =
        UnixListener::bind(socket).with_context(|| format!("Listen on {}", socket.display()))?;

    let mut hello = pid.unwrap_or(0).to_le_bytes().to_vec();
    hello.extend_from_slice(folder.as_os_str().as_encoded_bytes());
    let kept = Arc::new(Kept::new(hello, kind));
    // What is typed waits its turn here, so a program that stops reading
    // holds up neither a new size nor the word to stop.
    let (input, typed) = mpsc::channel::<Vec<u8>>();
    thread::spawn(move || {
        for data in typed {
            if writer.write_all(&data).and_then(|()| writer.flush()).is_err() {
                break;
            }
        }
    });
    let terminal = Arc::new(Terminal {
        input,
        master: master.map(Mutex::new),
        stop: AtomicBool::default(),
        background: AtomicBool::default(),
    });
    let reading = Arc::new(AtomicUsize::new(readers.len()));
    for reader in readers {
        let (kept, reading) = (Arc::clone(&kept), Arc::clone(&reading));
        thread::spawn(move || {
            copy(reader, kind == Kind::Chat, &kept);
            reading.fetch_sub(1, Ordering::Relaxed);
        });
    }
    let ended = Arc::new(AtomicBool::new(false));
    thread::spawn({
        let ended = Arc::clone(&ended);
        move || {
            wait();
            ended.store(true, Ordering::Relaxed);
        }
    });

    // Deck connects as soon as the socket is there, and is taken at once
    // rather than at the next tick, which a new pane would wait out.
    thread::spawn({
        let (kept, terminal) = (Arc::clone(&kept), Arc::clone(&terminal));
        move || {
            for stream in listener.incoming().flatten() {
                let _ = kept.attach(stream, &terminal);
            }
        }
    });

    let (mut ended_at, mut stopped_at) = (None, None);
    loop {
        if ended.load(Ordering::Relaxed) {
            let at = *ended_at.get_or_insert_with(Instant::now);
            // Something it started can hold the terminal open after it has gone.
            if reading.load(Ordering::Relaxed) == 0 || at.elapsed() > GRACE {
                break;
            }
        } else if let Some(at) = stopped_at {
            // A program deaf to the hangup, or a chat's to its stop, hears it again as its terminal or input closes.
            if Instant::now().duration_since(at) > STOPPING {
                break;
            }
        } else if terminal.stop.load(Ordering::Relaxed)
            || (!terminal.background.load(Ordering::Relaxed) && kept.done(pid, &terminal))
        {
            stopped_at = Some(Instant::now());
            stop();
        }
        thread::sleep(TICK);
    }
    let _ = fs::remove_file(socket);
    kept.let_go();
    Ok(())
}

/// A running program's ends: what it prints, what it reads, its terminal if
/// it has one, and how it is waited for and told to stop.
struct Running {
    pid: Option<u32>,
    readers: Vec<Box<dyn Read + Send>>,
    writer: Box<dyn Write + Send>,
    master: Option<Box<dyn MasterPty + Send>>,
    wait: Box<dyn FnOnce() + Send>,
    stop: Box<dyn FnMut() + Send>,
}

fn on_terminal(command: CommandBuilder, rows: u16, cols: u16) -> Result<Running> {
    let pair = native_pty_system().openpty(size(rows, cols)).map_err(|error| anyhow!(error))?;
    let mut child = pair.slave.spawn_command(command).map_err(|error| anyhow!(error))?;
    drop(pair.slave);
    let mut killer = child.clone_killer();
    Ok(Running {
        pid: child.process_id(),
        readers: vec![pair.master.try_clone_reader().map_err(|error| anyhow!(error))?],
        writer: pair.master.take_writer().map_err(|error| anyhow!(error))?,
        master: Some(pair.master),
        wait: Box::new(move || drop(child.wait())),
        stop: Box::new(move || drop(killer.kill())),
    })
}

/// Runs `command` on pipes, in a process group of its own, which what it
/// starts shares. What it says of trouble, on its other output, comes
/// through with the rest, a line at a time.
fn on_pipes(command: &CommandBuilder) -> Result<Running> {
    let argv = command.get_argv();
    let mut program = Command::new(argv.first().context("No program to run")?);
    program.args(&argv[1..]).env_clear().envs(command.iter_full_env_as_str());
    program.current_dir(command.get_cwd().context("No folder to run in")?);
    program.process_group(0);
    program.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = program.spawn()?;
    let pid = child.id();
    let (input, output, trouble) = (child.stdin.take(), child.stdout.take(), child.stderr.take());
    Ok(Running {
        pid: Some(pid),
        readers: vec![
            Box::new(output.context("The program has no output")?),
            Box::new(trouble.context("The program has no output")?),
        ],
        writer: Box::new(input.context("The program takes no input")?),
        master: None,
        wait: Box::new(move || drop(child.wait())),
        // Asked to end, as a terminal that closes asks, so it can finish what it writes,
        // with what it started in the background.
        stop: Box::new(move || {
            drop(Command::new("/bin/kill").args(["-TERM", "--", &format!("-{pid}")]).status());
        }),
    })
}

/// Passes on what a program prints until it prints no more: as it comes, or
/// for a chat a whole line at a time, so two outputs never mix inside a line.
fn copy(mut reader: Box<dyn Read + Send>, lines: bool, kept: &Kept) {
    if lines {
        let (mut reader, mut line) = (BufReader::new(reader), Vec::new());
        while let Ok(1..) = reader.read_until(b'\n', &mut line) {
            kept.printed(&line);
            line.clear();
        }
    } else {
        let mut chunk = [0; 8192];
        while let Ok(count @ 1..) = reader.read(&mut chunk) {
            kept.printed(&chunk[..count]);
        }
    }
}

/// The keeper's end of the program: its pseudoterminal, when it has one, and
/// what waits to be typed into it.
struct Terminal {
    master: Option<Mutex<Box<dyn MasterPty + Send>>>,
    input: Sender<Vec<u8>>,
    /// Deck asked for the program to stop.
    stop: AtomicBool,
    /// Deck put the program in the background, to run on while Deck is away.
    background: AtomicBool,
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
                if let Some(master) = &self.master {
                    let _ = master.lock().resize(size(rows, cols));
                }
            }
            (wire::STOP, _) => self.stop.store(true, Ordering::Relaxed),
            (wire::BACKGROUND, &[on]) => self.background.store(on != 0, Ordering::Relaxed),
            _ => {}
        }
    }
}

/// What the keeper holds of the program, and the connection Deck holds.
struct Kept {
    /// The first frame each connection gets.
    hello: Vec<u8>,
    kind: Kind,
    state: Mutex<State>,
}

struct State {
    log: Log,
    reports: Reports,
    /// What a chat is doing, by what was last said to it and by it.
    chat: Doing,
    /// When the program last printed.
    heard: Instant,
    /// Deck's connection, numbered so that one found gone late leaves the
    /// next be.
    client: Option<(u64, UnixStream)>,
    connections: u64,
    started: Instant,
}

impl Kept {
    fn new(hello: Vec<u8>, kind: Kind) -> Self {
        let state = State {
            log: Log::new(kind == Kind::Chat),
            reports: Reports::default(),
            chat: Doing::Resting,
            heard: Instant::now(),
            client: None,
            connections: 0,
            started: Instant::now(),
        };
        Self { hello, kind, state: Mutex::new(state) }
    }

    fn printed(&self, bytes: &[u8]) {
        let mut state = self.state.lock();
        state.log.push(bytes);
        if self.kind == Kind::Chat {
            if let Some(doing) = Said::of(bytes).and_then(|said| said.doing()) {
                state.chat = doing;
            }
        } else {
            state.reports.feed(bytes);
        }
        state.heard = Instant::now();
        if let Some((_, client)) = &mut state.client
            && wire::write(client, wire::OUTPUT, bytes).is_err()
        {
            state.client = None;
        }
    }

    /// Takes a connection from Deck, sends it all that was kept, then does
    /// what it asks until it goes. While another Deck holds the keeper, as
    /// when a second runs on the same store, the newcomer is told so and let
    /// go, and the first runs on undisturbed. A Deck that quits closes its
    /// connection, which the keeper sees at once, so one started again after
    /// it finds the keeper free.
    fn attach(self: &Arc<Self>, stream: UnixStream, terminal: &Arc<Terminal>) -> io::Result<()> {
        let mut listening = stream.try_clone()?;
        let mut writing = stream;
        let mut state = self.state.lock();
        if state.client.is_some() {
            drop(state);
            let _ = wire::write(&mut writing, wire::BUSY, &[]);
            return writing.shutdown(Shutdown::Both);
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
            // A chat's lines, which may come several to a frame or one over several.
            let mut partial = Vec::new();
            while let Ok((kind, body)) = wire::read(&mut listening) {
                // A chat told something, or answered, is at work until its turn ends.
                if kind == wire::INPUT && kept.kind == Kind::Chat {
                    partial.extend_from_slice(&body);
                    if let Some(end) = partial.iter().rposition(|&byte| byte == b'\n') {
                        let lines = partial[..end].split(|&byte| byte == b'\n');
                        if lines.filter_map(Said::of).any(|said| said.sets_to_work()) {
                            kept.state.lock().chat = Doing::Working;
                        }
                        partial.drain(..=end);
                    }
                }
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
    fn done(&self, pid: Option<u32>, terminal: &Terminal) -> bool {
        let state = self.state.lock();
        // Deck connects a moment after the program starts.
        let waited = state.connections > 0 || state.started.elapsed() > FIRST;
        if state.client.is_some() || !waited {
            return false;
        }
        let quiet = state.heard.elapsed();
        let doing = match self.kind {
            Kind::Shell => {
                let leader = terminal
                    .master
                    .as_ref()
                    .and_then(|master| master.lock().process_group_leader());
                return leader.is_none_or(|leader| u32::try_from(leader).ok() == pid);
            }
            Kind::Agent => state.reports.now(),
            Kind::Chat => Some(state.chat),
        };
        match doing {
            Some(Doing::Blocked) => false,
            Some(Doing::Working) => quiet > STUCK,
            Some(Doing::Resting) => true,
            None => quiet > QUIET,
        }
    }
}

/// What kind of line of JSON an agent a chat runs prints or is given:
/// Claude Code's frames, which name their type, or the requests, answers and
/// notifications of Codex's app server or of an agent speaking ACP.
#[derive(Deserialize)]
struct Said<'a> {
    #[serde(rename = "type")]
    kind: Option<&'a str>,
    method: Option<&'a str>,
    #[serde(default)]
    id: Option<serde::de::IgnoredAny>,
    /// An answer's result, or the text of Claude Code's last line of a turn.
    #[serde(default, borrow)]
    result: Option<&'a RawValue>,
}

/// An answer's result, as far as it tells that a prompt over ACP has ended.
#[derive(Deserialize)]
struct Outcome {
    #[serde(rename = "stopReason", default)]
    stop: Option<serde::de::IgnoredAny>,
}

impl<'a> Said<'a> {
    fn of(line: &'a [u8]) -> Option<Self> {
        serde_json::from_slice(line).ok()
    }

    /// What an agent that prints this is doing: done with its turn, or
    /// waiting for the person, who is asked something.
    fn doing(&self) -> Option<Doing> {
        match (self.kind, self.method, self.id.is_some()) {
            (Some("result"), ..) | (_, Some("turn/completed"), _) => Some(Doing::Resting),
            _ if self.result.is_some_and(|result| {
                serde_json::from_str::<Outcome>(result.get())
                    .is_ok_and(|outcome| outcome.stop.is_some())
            }) =>
            {
                Some(Doing::Resting)
            }
            (Some("control_request"), ..) | (_, Some(_), true) => Some(Doing::Blocked),
            _ => None,
        }
    }

    /// Whether an agent given this goes to work: something typed, or an answer.
    fn sets_to_work(&self) -> bool {
        matches!(
            (self.kind, self.method, self.id.is_some()),
            (Some("user" | "control_response"), ..)
                | (
                    _,
                    Some(
                        "turn/start"
                            | "turn/steer"
                            | "thread/compact/start"
                            | "review/start"
                            | "session/prompt"
                    ),
                    _
                )
                | (None, None, true)
        )
    }
}

/// What the program printed, as much as Deck needs to draw its screen again.
/// A chat's is kept in whole lines, which is how its driver reads them.
struct Log {
    lines: bool,
    head: Vec<u8>,
    tail: VecDeque<u8>,
}

impl Log {
    fn new(lines: bool) -> Self {
        Self { lines, head: Vec::new(), tail: VecDeque::new() }
    }

    /// Keeps `bytes`, which for a chat are a whole line.
    fn push(&mut self, bytes: &[u8]) {
        // A line goes to the head whole, if it fits and nothing went to the tail before it.
        let whole = match self.lines {
            false => bytes.len().min(HEAD - self.head.len()),
            true if self.tail.is_empty() && self.head.len() + bytes.len() <= HEAD => bytes.len(),
            true => 0,
        };
        self.head.extend_from_slice(&bytes[..whole]);
        self.tail.extend(&bytes[whole..]);
        let mut over = self.tail.len().saturating_sub(TAIL);
        // The tail starts with a line, never part of one.
        if self.lines && over > 0 {
            let end = self.tail.range(over - 1..).position(|&byte| byte == b'\n');
            over = end.map_or(self.tail.len(), |end| over + end);
        }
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
    fn a_chat_rests_once_its_agent_ends_a_turn_and_works_when_told_something() {
        let doing = |line: &str| Said::of(line.as_bytes()).and_then(|said| said.doing());
        // Claude Code ends a turn with a line whose result is its last words.
        let claude = r#"{"type":"result","subtype":"success","result":"I appended alpha.","is_error":false}"#;
        assert!(matches!(doing(claude), Some(Doing::Resting)));
        // Codex and ACP end one by a notification, or by the prompt's answer.
        assert!(matches!(
            doing(r#"{"method":"turn/completed","params":{}}"#),
            Some(Doing::Resting)
        ));
        assert!(matches!(
            doing(r#"{"jsonrpc":"2.0","id":3,"result":{"stopReason":"end_turn"}}"#),
            Some(Doing::Resting)
        ));
        assert!(doing(r#"{"jsonrpc":"2.0","id":2,"result":{"sessionId":"a"}}"#).is_none());
        let told = |line: &str| Said::of(line.as_bytes()).is_some_and(|said| said.sets_to_work());
        assert!(told(r#"{"type":"user","message":{"role":"user","content":"Hi"}}"#));
        assert!(told(r#"{"jsonrpc":"2.0","id":4,"method":"session/prompt","params":{}}"#));
        assert!(!told(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#));
    }

    #[test]
    fn the_log_keeps_its_start_and_its_end() {
        let mut log = Log::new(false);
        log.push(&vec![b'h'; HEAD - 1]);
        log.push(b"ab");
        log.push(&vec![b'm'; TAIL]);
        log.push(b"end");
        let replay = log.replay();
        assert_eq!(replay.len(), HEAD + TAIL);
        assert!(replay[..HEAD - 1].iter().all(|&byte| byte == b'h') && replay[HEAD - 1] == b'a');
        assert!(replay.ends_with(b"mmend"));
    }

    #[test]
    fn a_chats_log_keeps_whole_lines_in_order() {
        let mut log = Log::new(true);
        let line =
            |n: usize, size: usize| format!("{{\"n\":{n},\"pad\":\"{}\"}}\n", "x".repeat(size));
        // A line too long for what is left of the head goes to the tail, and so does all after it.
        let mut sizes = vec![HEAD / 2, HEAD / 2, 100];
        sizes.extend(std::iter::repeat_n(9000, (TAIL / 9000) + 50));
        for (n, size) in sizes.iter().enumerate() {
            log.push(line(n, *size).as_bytes());
        }
        let replay = log.replay();
        assert!(replay.len() <= HEAD + TAIL && replay.ends_with(b"}\n"));
        let told: Vec<u64> = (replay.split(|&byte| byte == b'\n').filter(|line| !line.is_empty()))
            .map(|line| {
                serde_json::from_slice::<serde_json::Value>(line).expect("a whole line")["n"]
                    .as_u64()
                    .expect("its number")
            })
            .collect();
        assert_eq!(told[0], 0, "the head keeps the first line");
        assert!(told.windows(2).all(|pair| pair[0] < pair[1]), "the lines kept their order");
        assert_eq!(told.last().copied(), Some(sizes.len() as u64 - 1));
    }
}
