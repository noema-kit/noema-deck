//! Shell panes: each runs one command on a pseudoterminal, so an agent's own
//! interface works inside Deck as it does in any terminal. Each terminal is
//! held by a keeper, a process of its own, so what a pane runs can outlive
//! Deck and be found again when Deck next starts.

mod environment;
mod keep;
pub(crate) mod link;
mod output;
mod request;
mod served;
mod wire;

use std::{
    collections::HashMap,
    env,
    ffi::OsStr,
    fs::{self, DirBuilder},
    io::Read,
    net::Shutdown,
    os::unix::{ffi::OsStrExt, fs::DirBuilderExt, net::UnixStream, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use anyhow::{Context, Result, bail, ensure};
use libproc::{
    bsd_info::BSDInfo,
    proc_pid::pidinfo,
    processes::{ProcFilter, pids_by_type},
};
use parking_lot::Mutex;
use portable_pty::{CommandBuilder, PtySize};
use serde::{Deserialize, Serialize};
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

pub(crate) use self::environment::{known as known_environment, login as login_environment};
pub use self::keep::{Kind, run_if_asked as keep_if_asked};
use self::output::Output;
pub use self::request::{Fork, Reply, Request, Shell, Start, Stray};
use crate::agent::{self, Launch};

/// The command that runs the user's own shell in `folder`, as a new terminal
/// tab would.
pub(crate) fn shell(folder: &Path) -> Result<Launch> {
    agent::require_folder(folder)?;
    let login = login_environment().and_then(|environment| {
        environment.iter().find_map(|(name, value)| (name == "SHELL").then(|| value.clone()))
    });
    let program = login
        .or_else(|| env::var("SHELL").ok())
        .filter(|shell| !shell.is_empty())
        .unwrap_or_else(|| "/bin/sh".into());
    Ok(Launch { folder: folder.into(), program, args: vec!["-l".into()], env: Vec::new() })
}

/// `launch` as a person would type it at a shell's prompt in `here`: going
/// to its folder first, where that is elsewhere, each word quoted as needed.
pub(crate) fn typed_line(launch: &Launch, here: &Path) -> String {
    let quoted = |word: &str| {
        let plain = !word.is_empty()
            && word
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-_./=:@%+,".contains(&byte));
        if plain { word.to_owned() } else { format!("'{}'", word.replace('\'', "'\\''")) }
    };
    let words =
        std::iter::once(launch.program.as_str()).chain(launch.args.iter().map(String::as_str));
    let command = words.map(quoted).collect::<Vec<_>>().join(" ");
    let there = match (here.canonicalize(), launch.folder.canonicalize()) {
        (Ok(here), Ok(folder)) => here == folder,
        _ => here == launch.folder,
    };
    if there {
        command
    } else {
        format!("cd {} && {command}", quoted(&launch.folder.to_string_lossy()))
    }
}

/// A pane's identity for as long as Deck runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PaneId(u32);

impl PaneId {
    #[cfg(test)]
    pub(crate) const fn new(id: u32) -> Self {
        Self(id)
    }
}

/// Every open pane.
pub struct Panes {
    last: AtomicU32,
    open: Mutex<HashMap<PaneId, Pane>>,
    /// The folder of the keepers' sockets.
    room: PathBuf,
    keeper: Keeper,
}

/// How a pane's keeper runs.
enum Keeper {
    /// As one of Deck's programs started again with [`keep::FLAG`], which
    /// outlives this one.
    Program(PathBuf),
    /// On a thread of this process, for tests.
    #[cfg(test)]
    Thread,
}

struct Pane {
    /// The socket to the pane's keeper. A program that stops reading leaves a
    /// write waiting, so each pane's writes go through a lock of its own, taken
    /// after the panes' lock is let go.
    keeper: Arc<Mutex<UnixStream>>,
    output: Arc<Output>,
    /// The process the pane runs, when the system names it.
    process: Option<u32>,
    /// Where the process was started.
    folder: PathBuf,
    /// The keeper's name, which finds it again.
    name: String,
}

impl Panes {
    /// Panes whose keepers listen in `room`, each run as `program`, which must
    /// be one of Deck's own: they run as keepers when asked.
    #[must_use]
    pub fn new(room: PathBuf, program: PathBuf) -> Self {
        Self::keeping(room, Keeper::Program(program))
    }

    fn keeping(room: PathBuf, keeper: Keeper) -> Self {
        Self { last: AtomicU32::default(), open: Mutex::default(), room, keeper }
    }

    /// Runs `launch` on a new pseudoterminal, with `environment` instead of
    /// this process's own when one is given. Answers the pane and its keeper's
    /// name, by which [`Panes::attach`] finds it again.
    pub fn open(
        &self,
        launch: &Launch,
        environment: Option<&[(String, String)]>,
        rows: u16,
        cols: u16,
        kind: Kind,
    ) -> Result<(PaneId, String)> {
        let command = command(launch, environment);
        // Missing, the program would be reported with every folder searched.
        ensure!(
            launch.program.contains('/') || on_path(&launch.program, command.get_env("PATH")),
            "`{}` is not installed, or not on the login shell's PATH",
            launch.program
        );
        // Whoever reaches a keeper can type into what it runs.
        DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.room)
            .with_context(|| format!("Make {}", self.room.display()))?;
        let id = self.next();
        let started = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
        let name = format!("{started:x}-{}", id.0);
        let socket = self.socket(&name);
        let stream = match &self.keeper {
            Keeper::Program(program) => start(program, &socket, kind, rows, cols, &command)?,
            #[cfg(test)]
            Keeper::Thread => {
                let at = socket.clone();
                thread::spawn(move || keep::keep(&at, kind, rows, cols, command));
                connect(&socket, None)?
            }
        };
        let (pane, first) =
            join(stream, &name)?.context("The pane's keeper answered another Deck")?;
        // A program's first words may ask the terminal something, which only
        // the terminal can answer, so they go out as any others.
        pane.output.push(&first);
        self.open.lock().insert(id, pane);
        Ok((id, name))
    }

    /// Finds the keeper named `name` again, as Deck does when it starts after
    /// being quit, and tells it the terminal's size. Answers the pane and what
    /// the program printed, as much as was kept.
    pub fn attach(&self, name: &str, rows: u16, cols: u16) -> Result<Attached> {
        let plain = name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
        ensure!(plain && !name.is_empty(), "No pane is named {name:?}");
        // This Deck may hold the keeper already, as when its window loads
        // again, and lets go of it first; or a Deck that has just quit held
        // it. Either way the keeper sees it let go a moment later.
        let held = {
            let mut open = self.open.lock();
            let id = open.iter().find(|(_, pane)| pane.name == name).map(|(id, _)| *id);
            id.and_then(|id| open.remove(&id))
        };
        let mine = held.is_some();
        if let Some(pane) = held {
            let _ = pane.keeper.lock().shutdown(Shutdown::Both);
        }
        let deadline = Instant::now() + Duration::from_secs(if mine { 2 } else { 1 });
        let socket = self.socket(name);
        let (pane, kept) = loop {
            let Ok(stream) = UnixStream::connect(&socket) else {
                // A keeper that was itself stopped leaves its socket behind.
                let _ = fs::remove_file(&socket);
                return Ok(Attached::Gone);
            };
            // One that was stopping takes the connection and leaves with it.
            match join(stream, name) {
                Ok(Some(joined)) => break joined,
                Ok(None) if Instant::now() < deadline => {
                    thread::sleep(Duration::from_millis(10));
                }
                Ok(None) => return Ok(Attached::Elsewhere),
                Err(_) => return Ok(Attached::Gone),
            }
        };
        wire::write(&mut *pane.keeper.lock(), wire::RESIZE, &sized(rows, cols))?;
        let id = self.next();
        self.open.lock().insert(id, pane);
        Ok(Attached::Here(id, String::from_utf8_lossy(&kept).into_owned()))
    }

    /// The shells kept here that no pane holds and `known` does not name, as
    /// when a list of open panes lost one: each with its keeper's name and
    /// the folder it started in. Each runs on with no way to reach it until
    /// it is found again, so Deck finds it again as a shell in the background.
    /// Agents and chats are left alone, as their keepers stop them once done.
    #[must_use]
    pub fn strays(&self, known: &[String]) -> Vec<(String, PathBuf)> {
        let Ok(mut system) = System::new() else { return Vec::new() };
        let words = ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always);
        system.refresh_processes_specifics(ProcessesToUpdate::All, true, words);
        let held: Vec<String> = self.open.lock().values().map(|pane| pane.name.clone()).collect();
        // A keeper started a moment ago may be one this Deck is still joining.
        let lines = system.processes().values().filter(|process| process.run_time() >= SETTLED);
        let lines = lines.map(|process| {
            process.cmd().iter().map(|word| word.to_string_lossy().into_owned()).collect()
        });
        strays_in(lines, &self.room, |name| known.iter().chain(&held).any(|other| other == name))
    }

    fn next(&self) -> PaneId {
        PaneId(self.last.fetch_add(1, Ordering::Relaxed) + 1)
    }

    fn socket(&self, name: &str) -> PathBuf {
        self.room.join(format!("{name}.sock"))
    }

    /// Waits up to `wait` for output. Answers with the text so far and whether
    /// the process has ended with nothing left to read.
    pub fn read(&self, pane: PaneId, wait: Duration) -> Result<(String, bool)> {
        // The pane is looked up and let go first, so a wait blocks no other pane.
        let output = self.with(pane, |pane| Ok(Arc::clone(&pane.output)))?;
        Ok(output.take(wait))
    }

    pub fn write(&self, pane: PaneId, data: &[u8]) -> Result<()> {
        self.tell(pane, wire::INPUT, data)
    }

    pub fn resize(&self, pane: PaneId, rows: u16, cols: u16) -> Result<()> {
        self.tell(pane, wire::RESIZE, &sized(rows, cols))
    }

    /// Puts the pane's program in the background, where its keeper runs it on
    /// while Deck is away, or takes it out again.
    pub fn background(&self, pane: PaneId, on: bool) -> Result<()> {
        self.tell(pane, wire::BACKGROUND, &[u8::from(on)])
    }

    fn tell(&self, pane: PaneId, kind: u8, body: &[u8]) -> Result<()> {
        let keeper = self.with(pane, |pane| Ok(Arc::clone(&pane.keeper)))?;
        Ok(wire::write(&mut *keeper.lock(), kind, body)?)
    }

    /// Stops the pane's process and forgets the pane. Telling its keeper can
    /// wait on the socket, so that happens on a thread of its own.
    pub fn close(&self, pane: PaneId) {
        if let Some(pane) = self.open.lock().remove(&pane) {
            pane.output.end();
            thread::spawn(move || wire::write(&mut *pane.keeper.lock(), wire::STOP, &[]));
        }
    }

    /// The process each open pane runs, which everything started in the pane
    /// descends from. A pane whose process has ended has none: the system
    /// may give its number to another.
    pub fn processes(&self) -> Vec<(PaneId, u32)> {
        let open = self.open.lock();
        let running = open.iter().filter(|(_, pane)| !pane.output.ended());
        running.filter_map(|(id, pane)| Some((*id, pane.process?))).collect()
    }

    /// Which of `paths`, as the pane's text writes them, name a file or a
    /// folder, each as its full path.
    pub fn locate(&self, pane: PaneId, paths: &[String]) -> Result<Vec<Option<PathBuf>>> {
        ensure!(paths.len() <= 200, "Too many paths to look for");
        let base = self.folder(pane)?;
        Ok(paths.iter().map(|path| link::locate(path, &base)).collect())
    }

    /// Opens a link from the pane's text: a web address, or a file or folder.
    pub fn follow(&self, pane: PaneId, link: &str) -> Result<()> {
        link::open(link, &self.folder(pane)?)
    }

    /// The ports that the pane's process, and what it started, listen on:
    /// the web pages it serves.
    pub fn served(&self, pane: PaneId) -> Result<Vec<u16>> {
        // An ended process's number may be another's by now.
        let process = self.with(pane, |pane| Ok(pane.process.filter(|_| !pane.output.ended())))?;
        Ok(process.map(served::ports).unwrap_or_default())
    }

    /// Where the pane's process works now, from which its text names paths: a
    /// shell's changes as it changes folder. Where it started, if the system
    /// does not say.
    pub fn folder(&self, pane: PaneId) -> Result<PathBuf> {
        let (process, started) = self.with(pane, |pane| Ok((pane.process, pane.folder.clone())))?;
        Ok(process.and_then(working_folder).unwrap_or(started))
    }

    /// Whether the pane's process waits at its prompt in `folder`: it works
    /// there now and has its terminal, as a shell does while nothing it
    /// started runs in front of it.
    pub fn waits_in(&self, pane: PaneId, folder: &Path) -> Result<bool> {
        let process = self.with(pane, |pane| Ok(pane.process.filter(|_| !pane.output.ended())))?;
        let there = |at: PathBuf| match (at.canonicalize(), folder.canonicalize()) {
            (Ok(at), Ok(folder)) => at == folder,
            _ => at == folder,
        };
        Ok(process
            .is_some_and(|process| in_front(process) && working_folder(process).is_some_and(there)))
    }

    /// What the pane's process runs in front of itself on its terminal, as
    /// a shell runs what was typed at its prompt. None while the process
    /// itself is in front.
    pub fn front(&self, pane: PaneId) -> Result<Option<Front>> {
        let process = self.with(pane, |pane| Ok(pane.process.filter(|_| !pane.output.ended())))?;
        let front =
            process.and_then(|process| group_in_front(process).filter(|front| *front != process));
        Ok(front.and_then(front_of))
    }

    /// Stops what the pane's process runs in front of itself, the whole
    /// process group, as a terminal's window closing would, and leaves the
    /// process. Nothing while the process itself is in front.
    pub fn stop_front(&self, pane: PaneId) -> Result<()> {
        let process = self.with(pane, |pane| Ok(pane.process.filter(|_| !pane.output.ended())))?;
        let Some(front) =
            process.and_then(|process| group_in_front(process).filter(|front| *front != process))
        else {
            return Ok(());
        };
        let stopped =
            Command::new("/bin/kill").args(["-TERM", "--", &format!("-{front}")]).status()?;
        ensure!(stopped.success(), "Could not stop what the pane runs");
        Ok(())
    }

    fn with<T>(&self, pane: PaneId, act: impl FnOnce(&mut Pane) -> Result<T>) -> Result<T> {
        act(self.open.lock().get_mut(&pane).context("That pane is closed")?)
    }
}

/// Letting go of a pane, as when Deck quits, leaves its keeper to stop the
/// program once that is done.
impl Drop for Pane {
    fn drop(&mut self) {
        let _ = self.keeper.lock().shutdown(Shutdown::Both);
    }
}

/// Whether a variable names the terminal Deck itself was started from, such
/// as iTerm2 when started with `cargo run` there. A pane passing it on would
/// claim to be that terminal, and a program would speak to it in that
/// terminal's dialect: Neovim told it runs in iTerm2 writes colours as
/// `38:2:R:G:B`, which a pane reads as other colours.
fn another_terminal(name: &str) -> bool {
    const NAMES: [&str; 10] = [
        "TERM_PROGRAM",
        "TERM_PROGRAM_VERSION",
        "TERM_SESSION_ID",
        "LC_TERMINAL",
        "LC_TERMINAL_VERSION",
        "COLORFGBG",
        "VTE_VERSION",
        "WT_SESSION",
        "WT_PROFILE_ID",
        "TERMINAL_EMULATOR",
    ];
    const PREFIXES: [&str; 6] =
        ["ITERM_", "KITTY_", "GHOSTTY_", "WEZTERM_", "ALACRITTY_", "KONSOLE_"];
    NAMES.contains(&name) || PREFIXES.iter().any(|prefix| name.starts_with(prefix))
}

fn command(launch: &Launch, environment: Option<&[(String, String)]>) -> CommandBuilder {
    let mut command = CommandBuilder::new(&launch.program);
    command.args(&launch.args);
    command.cwd(&launch.folder);
    if let Some(environment) = environment {
        command.env_clear();
        for (name, value) in environment.iter().filter(|(name, _)| !another_terminal(name)) {
            command.env(name, value);
        }
    } else {
        for (name, _) in std::env::vars_os() {
            if name.to_str().is_some_and(another_terminal) {
                command.env_remove(name);
            }
        }
    }
    for (name, value) in &launch.env {
        command.env(name, value);
    }
    // A pane is its own terminal, and says so as VS Code's does.
    command.env("TERM", "xterm-256color");
    command.env("COLORTERM", "truecolor");
    command.env("TERM_PROGRAM", "NoemaDeck");
    command.env("TERM_PROGRAM_VERSION", env!("CARGO_PKG_VERSION"));
    // Programs that cannot tell whether a terminal shows links, as Claude
    // Code and Antigravity cannot tell of Deck, print them only when told so.
    if command.get_env("FORCE_HYPERLINK").is_none() {
        command.env("FORCE_HYPERLINK", "1");
    }
    // A desktop app starts without a locale, and a shell without one counts
    // each byte of an accented letter or an icon as a character. A terminal
    // sets one when the profile does not.
    let locale = ["LC_ALL", "LC_CTYPE", "LANG"];
    if !locale.iter().any(|name| command.get_env(name).is_some_and(|value| !value.is_empty())) {
        command.env("LANG", "en_US.UTF-8");
    }
    command
}

/// Whether a file named `program` is in one of the folders of `path`.
fn on_path(program: &str, path: Option<&OsStr>) -> bool {
    path.is_some_and(|path| env::split_paths(path).any(|folder| folder.join(program).is_file()))
}

/// Whether `process` leads the process group in front on its terminal, as the
/// system tells: a shell's own while it waits at its prompt.
fn in_front(process: u32) -> bool {
    group_in_front(process) == Some(process)
}

/// The process group in front on the terminal of `process`, by the number of
/// the process that leads it.
fn group_in_front(process: u32) -> Option<u32> {
    let pid = i32::try_from(process).ok()?;
    pidinfo::<BSDInfo>(pid, 0).ok().map(|info| info.e_tpgid).filter(|group| *group > 0)
}

/// What runs in front of a pane's process: the words its leader was started
/// with, and the processes of its group, the leader first, as Codex's own
/// program runs beside the `node` that started it.
#[derive(Debug, PartialEq, Eq)]
pub struct Front {
    pub line: Vec<String>,
    pub processes: Vec<u32>,
}

/// What runs as the process group led by `leader`.
fn front_of(leader: u32) -> Option<Front> {
    let line = command_line(leader)?;
    let group = pids_by_type(ProcFilter::ByProgramGroup { pgrpid: leader }).unwrap_or_default();
    let started = group.into_iter().filter(|pid| *pid != leader && *pid != 0);
    Some(Front { line, processes: std::iter::once(leader).chain(started).collect() })
}

/// The words `process` was started with, its program first.
fn command_line(process: u32) -> Option<Vec<String>> {
    let pid = Pid::from_u32(process);
    let mut system = System::new().ok()?;
    let words = ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always);
    system.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), false, words);
    let line: Vec<_> =
        system.process(pid)?.cmd().iter().map(|word| word.to_string_lossy().into_owned()).collect();
    (!line.is_empty()).then_some(line)
}

/// The folder `process` works in.
fn working_folder(process: u32) -> Option<PathBuf> {
    if cfg!(target_os = "linux") {
        return std::fs::read_link(format!("/proc/{process}/cwd")).ok();
    }
    let pid = process.to_string();
    let found = Command::new("/usr/sbin/lsof")
        .args(["-a", "-p", &pid, "-d", "cwd", "-Fn"])
        .output()
        .ok()?;
    let text = String::from_utf8(found.stdout).ok()?;
    text.lines().find_map(|line| line.strip_prefix('n')).map(PathBuf::from)
}

/// Starts a keeper as `program` for `command`, out of Deck's own process
/// group, so a Control-C where Deck was started stops Deck alone, and connects
/// to it.
fn start(
    program: &Path,
    socket: &Path,
    kind: Kind,
    rows: u16,
    cols: u16,
    command: &CommandBuilder,
) -> Result<UnixStream> {
    let mut keeper = Command::new(program);
    keeper.arg(keep::FLAG).arg(socket).arg(kind.name());
    keeper.args([rows.to_string(), cols.to_string()]);
    keeper.arg(command.get_cwd().context("No folder to run in")?).args(command.get_argv());
    keeper.env_clear().envs(command.iter_full_env_as_str());
    keeper.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped()).process_group(0);
    let mut child = keeper.spawn().context("Start the pane's keeper")?;
    let stream = connect(socket, Some(&mut child));
    drop(child.stderr.take());
    // Waited for, so it leaves nothing behind when it ends.
    thread::spawn(move || child.wait());
    stream
}

/// Connects to a keeper once it listens, or says why it stopped first.
fn connect(socket: &Path, mut keeper: Option<&mut Child>) -> Result<UnixStream> {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Ok(stream) = UnixStream::connect(socket) {
            return Ok(stream);
        }
        if let Some(child) = keeper.as_deref_mut()
            && let Some(status) = child.try_wait()?
        {
            let mut said = String::new();
            if let Some(mut stderr) = child.stderr.take() {
                let _ = stderr.read_to_string(&mut said);
            }
            match said.trim() {
                "" => bail!("The pane's keeper stopped: {status}"),
                said => bail!("{said}"),
            }
        }
        ensure!(Instant::now() < deadline, "The pane's keeper did not start");
        thread::sleep(Duration::from_millis(5));
    }
}

/// How long, in seconds, a keeper runs before it may count as a stray.
const SETTLED: u64 = 5;

/// The shells among the keepers that `lines`, processes' command lines, run
/// on a socket in `room`, other than those `claimed`: each keeper's name and
/// its folder. A keeper's line is `--keep SOCKET KIND ROWS COLS FOLDER ...`.
fn strays_in(
    lines: impl Iterator<Item = Vec<String>>,
    room: &Path,
    claimed: impl Fn(&str) -> bool,
) -> Vec<(String, PathBuf)> {
    // The same folder, however it was named.
    let room = fs::canonicalize(room).unwrap_or_else(|_| room.to_owned());
    let mut found: Vec<_> = lines
        .filter_map(|line| {
            let [_, flag, socket, kind, _, _, folder, ..] = line.as_slice() else { return None };
            let socket = Path::new(socket);
            let name = socket.file_stem()?.to_str()?;
            let here = socket
                .parent()
                .and_then(|at| fs::canonicalize(at).ok())
                .is_some_and(|at| at == room);
            let ours = flag == keep::FLAG && here && kind == Kind::Shell.name();
            (ours && !claimed(name) && socket.exists())
                .then(|| (name.to_owned(), PathBuf::from(folder)))
        })
        .collect();
    found.sort();
    found
}

/// What became of finding a keeper again.
#[derive(Debug)]
pub enum Attached {
    /// The pane, and what its program printed, as much as was kept.
    Here(PaneId, String),
    /// Another Deck holds it, and keeps it.
    Elsewhere,
    /// It has gone, with its program.
    Gone,
}

impl Attached {
    /// The pane found, if it was.
    #[must_use]
    pub fn here(self) -> Option<(PaneId, String)> {
        if let Self::Here(pane, kept) = self { Some((pane, kept)) } else { None }
    }
}

/// Reads a keeper's greeting and all it kept, then copies what follows into
/// the pane's output, which ends when the keeper goes, as it does once the
/// program has ended. `None` while another Deck holds the keeper.
fn join(stream: UnixStream, name: &str) -> Result<Option<(Pane, Vec<u8>)>> {
    let mut reader = stream.try_clone()?;
    // A keeper whose program ended at once may have gone already. macOS then
    // refuses to set anything on the socket, and what the keeper sent is
    // still there to read, so a refusal here is no failure.
    let _ = reader.set_read_timeout(Some(Duration::from_secs(10)));
    let (kind, hello) = wire::read(&mut reader).context("The pane's keeper did not answer")?;
    if kind == wire::BUSY {
        return Ok(None);
    }
    let (wire::HELLO, [a, b, c, d, folder @ ..]) = (kind, hello.as_slice()) else {
        bail!("The pane's keeper answered with something else");
    };
    let (process, folder) =
        (u32::from_le_bytes([*a, *b, *c, *d]), PathBuf::from(OsStr::from_bytes(folder)));
    let mut kept = Vec::new();
    loop {
        match wire::read(&mut reader)? {
            (wire::OUTPUT, part) => kept.extend_from_slice(&part),
            (wire::LIVE, _) => break,
            _ => {}
        }
    }
    let _ = reader.set_read_timeout(None);
    let output = Arc::new(Output::default());
    let written = Arc::clone(&output);
    thread::spawn(move || {
        while let Ok((kind, body)) = wire::read(&mut reader) {
            if kind == wire::OUTPUT {
                written.push(&body);
            }
        }
        written.end();
    });
    let keeper = Arc::new(Mutex::new(stream));
    let process = (process != 0).then_some(process);
    Ok(Some((Pane { keeper, output, process, folder, name: name.to_owned() }, kept)))
}

fn size(rows: u16, cols: u16) -> PtySize {
    PtySize { rows: rows.max(1), cols: cols.max(1), pixel_width: 0, pixel_height: 0 }
}

/// Rows and columns as a keeper takes them.
fn sized(rows: u16, cols: u16) -> [u8; 4] {
    let ([rows_low, rows_high], [cols_low, cols_high]) = (rows.to_le_bytes(), cols.to_le_bytes());
    [rows_low, rows_high, cols_low, cols_high]
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    fn shell(script: &str) -> Launch {
        let args = vec!["-c".into(), script.into()];
        Launch { folder: env::temp_dir(), program: "/bin/sh".into(), args, env: Vec::new() }
    }

    /// Panes whose keepers run on threads, in a folder of their own.
    fn panes() -> Result<(tempfile::TempDir, Panes)> {
        let room = tempfile::tempdir()?;
        let panes = Panes::keeping(room.path().join("keep"), Keeper::Thread);
        Ok((room, panes))
    }

    fn open(panes: &Panes, script: &str, kind: Kind) -> Result<(PaneId, String)> {
        panes.open(&shell(script), None, 24, 80, kind)
    }

    /// Whether process `pid` still runs.
    fn alive(pid: &str) -> Result<bool> {
        Ok(Command::new("kill").args(["-0", pid]).output()?.status.success())
    }

    /// Waits for `holds` to hold, for up to five seconds.
    fn soon(mut holds: impl FnMut() -> Result<bool>) -> Result<bool> {
        for _ in 0..100 {
            if holds()? {
                return Ok(true);
            }
            thread::sleep(Duration::from_millis(50));
        }
        Ok(false)
    }

    /// Reads until `text` has come, for up to ten seconds, and answers all that came.
    fn read_until(panes: &Panes, pane: PaneId, text: &str) -> Result<String> {
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut read = String::new();
        while !read.contains(text) {
            ensure!(Instant::now() < deadline, "{text:?} did not come: {read:?}");
            let (more, ended) = panes.read(pane, Duration::from_millis(200))?;
            ensure!(!more.is_empty() || !ended, "the pane ended before {text:?}: {read:?}");
            read += &more;
        }
        Ok(read)
    }

    /// Reads until the pane prints `pid=` and a number, and answers the number.
    fn read_pid(panes: &Panes, pane: PaneId) -> Result<String> {
        let mut read = String::new();
        loop {
            // A shell first shows the command typed, `echo pid=$$`.
            let found = read.split("pid=").skip(1).find_map(|after| {
                let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
                (!digits.is_empty() && after.len() > digits.len()).then_some(digits)
            });
            if let Some(pid) = found {
                return Ok(pid);
            }
            read += &read_until(panes, pane, "pid=")?;
            read += &panes.read(pane, Duration::from_millis(200))?.0;
        }
    }

    /// Reads until the pane's process ends.
    fn read_all(panes: &Panes, pane: PaneId) -> Result<String> {
        let mut text = String::new();
        loop {
            let (more, ended) = panes.read(pane, Duration::from_secs(10))?;
            text += &more;
            if ended {
                return Ok(text);
            }
        }
    }

    #[test]
    fn a_pane_carries_input_and_output_and_knows_its_size() -> Result<()> {
        let (_room, panes) = panes()?;
        let script = "stty size; read line; echo \"got $line in $PWD\"";
        let (pane, _) = panes.open(&shell(script), None, 30, 100, Kind::Agent)?;

        panes.write(pane, "héllo\n".as_bytes())?;
        let text = read_all(&panes, pane)?;

        assert!(text.contains("30 100"), "{text:?}");
        let folder = env::temp_dir().canonicalize()?;
        assert!(text.contains(&format!("got héllo in {}", folder.display())), "{text:?}");
        Ok(())
    }

    #[test]
    fn resizing_reaches_the_process() -> Result<()> {
        let (_room, panes) = panes()?;
        let (pane, _) = open(&panes, "read line; stty size", Kind::Agent)?;

        panes.resize(pane, 40, 120)?;
        panes.write(pane, b"\n")?;

        assert!(read_all(&panes, pane)?.contains("40 120"));
        Ok(())
    }

    #[test]
    fn closing_a_pane_stops_its_process() -> Result<()> {
        let (_room, panes) = panes()?;
        let (pane, _) = open(&panes, "echo pid=$$; exec sleep 600", Kind::Agent)?;
        let pid = read_pid(&panes, pane)?;
        assert!(alive(&pid)?);

        panes.close(pane);

        assert!(panes.read(pane, Duration::ZERO).is_err());
        assert!(panes.write(pane, b"x").is_err());
        assert!(soon(|| Ok(!alive(&pid)?))?, "process {pid} outlived its pane");
        Ok(())
    }

    #[test]
    fn a_pane_ends_with_its_process_even_if_the_terminal_stays_open() -> Result<()> {
        let (_room, panes) = panes()?;

        let (pane, _) = open(&panes, "sleep 20 & echo started", Kind::Agent)?;

        assert!(read_all(&panes, pane)?.contains("started"));
        Ok(())
    }

    #[test]
    fn a_pane_can_run_with_another_environment() -> Result<()> {
        let (_room, panes) = panes()?;
        let environment = [("DECK".to_owned(), "set".to_owned())];
        let script = "echo $DECK-${HOME:-nohome}-$TERM";

        let (pane, _) = panes.open(&shell(script), Some(&environment), 24, 80, Kind::Agent)?;

        assert!(read_all(&panes, pane)?.contains("set-nohome-xterm-256color"));
        Ok(())
    }

    #[test]
    fn a_missing_program_is_named_without_every_folder_searched() -> Result<()> {
        let launch = Launch {
            folder: env::temp_dir(),
            program: "deck-no-such-program".into(),
            args: Vec::new(),
            env: Vec::new(),
        };
        let environment = [("PATH".to_owned(), "/usr/bin:/bin".to_owned())];
        let (_room, panes) = panes()?;
        let opened = panes.open(&launch, Some(&environment), 24, 80, Kind::Agent);
        let error = opened.err().context("a missing program opened")?;
        assert_eq!(
            error.to_string(),
            "`deck-no-such-program` is not installed, or not on the login shell's PATH"
        );
        assert!(on_path("sh", Some(OsStr::new("/usr/bin:/bin"))));
        Ok(())
    }

    #[test]
    fn a_shell_no_pane_claims_is_a_stray_and_other_keepers_are_not() -> Result<()> {
        let room = tempfile::tempdir()?;
        let other = tempfile::tempdir()?;
        for name in ["lost", "kept", "agent"] {
            fs::write(room.path().join(format!("{name}.sock")), "")?;
        }
        fs::write(other.path().join("elsewhere.sock"), "")?;
        let keeper = |at: &Path, name: &str, kind: &str| {
            let socket = at.join(format!("{name}.sock")).to_string_lossy().into_owned();
            ["deck", keep::FLAG, &socket, kind, "24", "80", "/work", "/bin/zsh", "-l"]
                .map(String::from)
                .to_vec()
        };
        let lines = vec![
            keeper(room.path(), "lost", "shell"),
            // One the panes claim, an agent, another store's, one whose socket is gone, and no keeper at all.
            keeper(room.path(), "kept", "shell"),
            keeper(room.path(), "agent", "agent"),
            keeper(other.path(), "elsewhere", "shell"),
            keeper(room.path(), "gone", "shell"),
            vec!["/bin/zsh".into(), "-l".into()],
        ];
        let found = strays_in(lines.into_iter(), room.path(), |name| name == "kept");
        assert_eq!(found, [("lost".to_owned(), PathBuf::from("/work"))]);
        Ok(())
    }

    #[test]
    fn a_pane_outlives_deck_and_is_found_again_with_what_it_printed() -> Result<()> {
        let (room, panes) = panes()?;
        let working = "printf '\\033]7501;state=working\\007'";
        let script = format!("{working}; echo before; read line; echo \"got $line\"; sleep 600");
        let (pane, keeper) = open(&panes, &script, Kind::Agent)?;
        read_until(&panes, pane, "before")?;
        // Deck quits: its sockets close and the keeper is left alone.
        drop(panes);

        let again = Panes::keeping(room.path().join("keep"), Keeper::Thread);
        let (_, kept) = again.attach(&keeper, 30, 100)?.here().context("the keeper was gone")?;
        assert!(kept.contains("before"), "{kept:?}");
        // A second Deck on the same store finds it held, and leaves it to the first.
        let second = Panes::keeping(room.path().join("keep"), Keeper::Thread);
        assert!(matches!(second.attach(&keeper, 24, 80)?, Attached::Elsewhere));
        // The Deck that holds it takes it again, as its window does when it loads again.
        let (pane, _) =
            again.attach(&keeper, 30, 100)?.here().context("its own keeper was held")?;
        again.write(pane, b"after\n")?;
        read_until(&again, pane, "got after")?;
        again.close(pane);
        assert!(
            soon(|| Ok(matches!(again.attach(&keeper, 24, 80)?, Attached::Gone)))?,
            "the keeper outlived its pane"
        );
        Ok(())
    }

    #[test]
    fn a_chat_runs_on_pipes_and_its_lines_come_whole() -> Result<()> {
        let (_room, panes) = panes()?;
        let script = r#"echo trouble >&2; while read -r line; do echo "got $line"; done"#;
        let (pane, _) = open(&panes, script, Kind::Chat)?;
        panes.write(pane, b"{\"a\":1}\n")?;
        let mut text = read_until(&panes, pane, "got {\"a\":1}\n")?;
        // What it says of trouble comes too, a line of its own, before or after.
        if !text.contains("trouble\n") {
            text += &read_until(&panes, pane, "trouble\n")?;
        }
        // A terminal would show what was typed as well, and end each line with two characters.
        assert_eq!(text.matches("{\"a\":1}").count(), 1, "{text:?}");
        assert!(!text.contains('\r'), "{text:?}");
        panes.close(pane);
        Ok(())
    }

    #[test]
    fn a_shell_waits_in_its_folder_until_it_moves_or_runs_something() -> Result<()> {
        let (_room, panes) = panes()?;
        let interactive = Launch {
            folder: env::temp_dir(),
            program: "/bin/sh".into(),
            args: vec!["-i".into()],
            env: Vec::new(),
        };
        let (pane, _) = panes.open(&interactive, None, 24, 80, Kind::Shell)?;
        // The temporary folder is named through a link on macOS, and found all the same.
        let (here, root) = (env::temp_dir(), Path::new("/"));
        assert!(soon(|| panes.waits_in(pane, &here))?, "a shell that waits was not at its prompt");
        assert!(!panes.waits_in(pane, root)?, "a shell waited where it was not");
        panes.write(pane, b"cd /\n")?;
        assert!(soon(|| panes.waits_in(pane, root))?, "a shell that moved did not wait there");
        panes.write(pane, b"sleep 30\n")?;
        assert!(soon(|| Ok(!panes.waits_in(pane, root)?))?, "a shell running a command waited");
        panes.close(pane);
        Ok(())
    }

    #[test]
    fn a_command_is_typed_with_its_words_quoted_from_its_folder() {
        let launch = Launch {
            folder: "/work/a b".into(),
            program: "claude".into(),
            args: ["--resume", "7a4c", "--settings", "{\"theme\":\"it's\"}"]
                .map(String::from)
                .to_vec(),
            env: Vec::new(),
        };
        let command = r#"claude --resume 7a4c --settings '{"theme":"it'\''s"}'"#;
        assert_eq!(
            typed_line(&launch, Path::new("/elsewhere")),
            format!("cd '/work/a b' && {command}")
        );
        assert_eq!(typed_line(&launch, Path::new("/work/a b")), command);
    }

    #[test]
    fn what_a_shell_runs_in_front_is_named_and_stopped_while_the_shell_stays() -> Result<()> {
        let (_room, panes) = panes()?;
        let interactive = Launch {
            folder: env::temp_dir(),
            program: "/bin/sh".into(),
            args: vec!["-i".into()],
            env: Vec::new(),
        };
        let (pane, _) = panes.open(&interactive, None, 24, 80, Kind::Shell)?;
        assert!(soon(|| panes.waits_in(pane, &env::temp_dir()))?, "the shell did not prompt");
        assert_eq!(panes.front(pane)?, None, "a shell at its prompt ran something");
        panes.write(pane, b"sleep 30\n")?;
        let line = ["sleep", "30"].map(String::from).to_vec();
        assert!(
            soon(|| Ok(panes.front(pane)?.is_some_and(|front| front.line == line)))?,
            "what the shell ran was not named"
        );
        panes.stop_front(pane)?;
        assert!(soon(|| Ok(panes.front(pane)?.is_none()))?, "what the shell ran did not stop");
        panes.write(pane, b"echo still-here\n")?;
        read_until(&panes, pane, "still-here")?;
        panes.close(pane);
        Ok(())
    }

    #[test]
    fn closing_a_chat_stops_its_agent_with_what_it_started() -> Result<()> {
        let (_room, panes) = panes()?;
        // It says the number of what it started in the background, and waits for that.
        let (pane, _) = open(&panes, r#"sleep 600 & echo "pid=$! "; wait"#, Kind::Chat)?;
        let started = read_pid(&panes, pane)?;
        panes.close(pane);
        assert!(soon(|| Ok(!alive(&started)?))?, "what the chat's agent started outlived it");
        Ok(())
    }

    #[test]
    fn with_deck_away_a_chat_ends_once_its_turn_has_and_waits_while_it_asks() -> Result<()> {
        let (_room, panes) = panes()?;
        // Each says its process number, then answers what it is told with a line of its own.
        let chat = |told: &[u8], answer: &str| {
            let script =
                format!(r#"echo "pid=$$ "; read -r line; echo '{answer}'; exec sleep 600"#);
            let (pane, _) = open(&panes, &script, Kind::Chat)?;
            let pid = read_pid(&panes, pane)?;
            panes.write(pane, told)?;
            read_until(&panes, pane, answer)?;
            Ok::<_, anyhow::Error>(pid)
        };
        // Claude Code's frames, and the messages of Codex's app server.
        let (claude, codex) =
            (b"{\"type\":\"user\"}\n", b"{\"method\":\"turn/start\",\"id\":\"turn:1\"}\n");
        let done = [
            chat(claude, r#"{"type":"result"}"#)?,
            chat(codex, r#"{"method":"turn/completed","params":{}}"#)?,
        ];
        let busy = [
            chat(claude, r#"{"type":"control_request"}"#)?,
            chat(claude, r#"{"type":"assistant"}"#)?,
            chat(codex, r#"{"method":"item/fileChange/requestApproval","id":0}"#)?,
            chat(codex, r#"{"method":"item/agentMessage/delta","params":{}}"#)?,
        ];
        // One never told anything has no turn to end.
        let (idle, _) = open(&panes, r#"echo "pid=$$ "; exec sleep 600"#, Kind::Chat)?;
        let idle = read_pid(&panes, idle)?;
        drop(panes);

        let gone = |pid: &str| soon(|| Ok(!alive(pid)?));
        for pid in &done {
            assert!(gone(pid)?, "a chat whose turn ended kept running");
        }
        assert!(gone(&idle)?, "a chat told nothing kept running");
        for pid in busy {
            assert!(alive(&pid)?, "a chat that asks, or one at work, was stopped");
            Command::new("kill").arg(&pid).status()?;
        }
        Ok(())
    }

    #[test]
    fn with_deck_away_a_keeper_stops_what_is_done_and_keeps_what_is_not() -> Result<()> {
        let (room, panes) = panes()?;
        let interactive = Launch {
            folder: env::temp_dir(),
            program: "/bin/sh".into(),
            args: vec!["-i".into()],
            env: Vec::new(),
        };
        // Each pane prints its process number, the busy shell then runs a
        // command, and the last shell waits at its prompt in the background.
        let mut started = Vec::new();
        for (kind, script) in [
            (Kind::Agent, Some("working")),
            (Kind::Agent, Some("blocked")),
            (Kind::Agent, Some("done")),
            (Kind::Shell, None),
            (Kind::Shell, None),
            (Kind::Shell, None),
        ] {
            let (pane, keeper) = if let Some(state) = script {
                let report = format!("printf '\\033]7501;state={state}\\007'");
                open(&panes, &format!("{report}; echo pid=$$; exec sleep 600"), kind)?
            } else {
                let (pane, keeper) = panes.open(&interactive, None, 24, 80, kind)?;
                panes.write(pane, b"echo pid=$$\n")?;
                (pane, keeper)
            };
            started.push((pane, keeper, read_pid(&panes, pane)?));
        }
        let [working, waiting, done, idle, busy, background] = started.as_slice() else {
            unreachable!()
        };
        panes.write(busy.0, b"sleep 600\n")?;
        panes.background(background.0, true)?;
        thread::sleep(Duration::from_millis(300));
        drop(panes);

        let gone = |pid: &str| soon(|| Ok(!alive(pid)?));
        assert!(gone(&done.2)?, "an agent that said it was done kept running");
        assert!(gone(&idle.2)?, "a shell at its prompt kept running");
        for (_, keeper, pid) in [working, waiting, busy, background] {
            assert!(
                alive(pid)?,
                "a working agent, a waiting one, a busy shell or one in the background was stopped"
            );
            let again = Panes::keeping(room.path().join("keep"), Keeper::Thread);
            let (pane, _) =
                again.attach(keeper, 24, 80)?.here().context("a busy keeper was gone")?;
            again.close(pane);
            assert!(gone(pid)?, "closing a found pane left its process running");
        }
        Ok(())
    }

    #[test]
    fn a_pane_does_not_claim_the_terminal_deck_was_started_from() {
        let environment = [
            ("TERM_PROGRAM".to_owned(), "iTerm.app".to_owned()),
            ("LC_TERMINAL".to_owned(), "iTerm2".to_owned()),
            ("ITERM_SESSION_ID".to_owned(), "w0t0p0".to_owned()),
            ("HOME".to_owned(), "/home/someone".to_owned()),
        ];
        let command = command(&shell("true"), Some(&environment));
        let value = |name| command.get_env(name).and_then(std::ffi::OsStr::to_str);
        assert_eq!(value("TERM_PROGRAM"), Some("NoemaDeck"));
        assert_eq!((value("LC_TERMINAL"), value("ITERM_SESSION_ID")), (None, None));
        assert_eq!(value("HOME"), Some("/home/someone"));
    }

    #[test]
    fn a_pane_has_a_locale_and_keeps_the_profiles_own() {
        let launch = shell("true");
        let lang = |environment: &[(String, String)]| {
            command(&launch, Some(environment)).get_env("LANG").map(std::ffi::OsStr::to_owned)
        };
        assert_eq!(lang(&[]), Some("en_US.UTF-8".into()));
        assert_eq!(lang(&[("LANG".into(), "C.UTF-8".into())]), Some("C.UTF-8".into()));
        assert_eq!(lang(&[("LC_ALL".into(), "de_DE.UTF-8".into())]), None);
    }
}
