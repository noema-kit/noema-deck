//! What Git says of a folder: the repository holding it and its worktrees,
//! what changed against a base, which entries it ignores, a file's text at a
//! commit or in the index, every file it knows of, and where text occurs.
//!
//! Deck asks the `git` the person uses, in their login shell's environment,
//! and never takes Git's optional locks, so a look every few seconds never
//! gets in the way of an agent's own commands.

use std::{
    borrow::Cow,
    collections::{BTreeSet, HashMap, HashSet},
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::LazyLock,
};

use anyhow::{Context, Result, bail};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use super::{Listing, Stamp, stamp};
use crate::pane::known_environment;

/// The most changes listed. A repository with more says how many it left out.
const CHANGES_MOST: usize = 1000;
/// The largest new file whose lines are counted.
const COUNTED_MOST: u64 = 1 << 20;
/// The most places a search answers with.
const MATCHES_MOST: usize = 500;
/// The most files a folder's list of names holds.
const NAMES_MOST: usize = 50_000;

/// What the work is compared against.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Base {
    /// Everything not yet committed, staged or not, with new files.
    #[default]
    Uncommitted,
    /// What is staged, against the last commit.
    Staged,
    /// What is not staged yet, against the index, with new files.
    Unstaged,
    /// Everything since the branch left the default branch, committed or not.
    Branch,
}

/// The changes of the repository that holds a folder, against a base.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Changes {
    /// The repository's top folder, or `None` when the folder is in none.
    pub root: Option<String>,
    /// What the repository is called: its remote's name, else its folder's.
    pub name: Option<String>,
    /// The branch checked out, or `None` when detached.
    pub branch: Option<String>,
    pub base: Base,
    /// For [`Base::Branch`], the branch compared against, as `origin/main`,
    /// when the fork point was found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub against: Option<String>,
    pub files: Vec<Change>,
    /// How many changes were left out.
    pub more: usize,
    /// With a session asked about, the files in the repository its agent
    /// wrote, from the top folder, whether or not they are still uncommitted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub written: Option<Vec<String>>,
}

/// One changed file, from the repository's top folder.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    pub path: String,
    /// The name it had before it was renamed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    pub kind: Kind,
    /// Lines added and removed, or `None` for what is not text.
    pub added: Option<u64>,
    pub removed: Option<u64>,
    /// When the file in the work tree last changed, so a view can tell which
    /// comparisons to read again.
    pub stamp: Option<Stamp>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Modified,
    Added,
    Deleted,
    Renamed,
    Untracked,
    /// Left unmerged by a merge or a rebase.
    Conflicted,
}

/// A repository, or a worktree of one, that a view can compare in.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Repo {
    pub root: String,
    pub name: String,
    pub branch: Option<String>,
    /// Whether it is a linked worktree rather than a repository's own folder.
    pub worktree: bool,
}

/// A place a search found its text.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Match {
    /// The file, from the folder searched.
    pub path: String,
    pub line: u64,
    pub text: String,
}

/// Runs `git` in `folder` with `args`. `input` is written from a thread of
/// its own, since `check-ignore` answers while it still reads.
fn git(folder: &Path, args: &[&str], input: Option<&[u8]>) -> Result<Output> {
    let mut child = command(folder, args)
        .stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() })
        .stderr(Stdio::piped())
        .spawn()
        .context("Run git")?;
    let stdin = child.stdin.take();
    std::thread::scope(|scope| {
        if let (Some(input), Some(mut stdin)) = (input, stdin) {
            scope.spawn(move || stdin.write_all(input));
        }
        child.wait_with_output().context("Run git")
    })
}

/// `git` in `folder` with `args`, in the login shell's environment once it is
/// known. Git's optional locks are never taken, and neither a repository's
/// file monitor nor a person's wish to reach into submodules is followed.
fn command(folder: &Path, args: &[&str]) -> Command {
    let mut command = Command::new("git");
    if let Some(login) = known_environment() {
        command.envs(login.iter().map(|(name, value)| (name, value)));
    }
    command
        .env("GIT_OPTIONAL_LOCKS", "0")
        .args(["-c", "core.quotePath=false", "-c", "color.ui=false"])
        .args(["-c", "core.fsmonitor=false", "-c", "submodule.recurse=false"])
        .args(args)
        .current_dir(folder)
        .stdout(Stdio::piped());
    command
}

/// What `git` printed in `folder`, failing with what it said when it failed.
fn run(folder: &Path, args: &[&str]) -> Result<Vec<u8>> {
    let output = git(folder, args, None)?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr);
        bail!("git {}: {}", args.first().unwrap_or(&""), said.trim().trim_start_matches("fatal: "));
    }
    Ok(output.stdout)
}

/// What `git` printed in `folder`, if it succeeded.
fn said(folder: &Path, args: &[&str]) -> Option<String> {
    let output = git(folder, args, None).ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim_end().to_owned())
}

/// The fields of Git's `-z` output.
fn fields(output: &[u8]) -> impl Iterator<Item = Cow<'_, str>> {
    output.split(|&byte| byte == 0).filter(|field| !field.is_empty()).map(String::from_utf8_lossy)
}

/// The top folder of the repository holding `folder`, if any.
pub(super) fn root(folder: &Path) -> Option<PathBuf> {
    said(folder, &["rev-parse", "--show-toplevel"]).map(PathBuf::from)
}

/// The nearest folder at or above `folder` that holds a `.git`, found without
/// running Git: a repository's top folder, or a worktree's or submodule's.
fn top_of(folder: &Path) -> Option<&Path> {
    folder.ancestors().find(|folder| folder.join(".git").exists())
}

/// A repository as one `rev-parse` sees it from a folder in it.
struct Head {
    top: PathBuf,
    /// The branch checked out, or `None` when detached.
    branch: Option<String>,
    /// Whether it has a commit yet.
    born: bool,
}

/// The repository holding `folder`, if any. Before the first commit
/// `rev-parse` cannot name the branch, which `HEAD` still points to.
fn head(folder: &Path) -> Option<Head> {
    let args = ["rev-parse", "--show-toplevel", "--abbrev-ref", "--verify", "--quiet", "HEAD"];
    let output = git(folder, &args, None).ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let mut lines = text.lines();
    let top = PathBuf::from(lines.next().filter(|top| !top.is_empty())?);
    let born = output.status.success();
    let branch = if born {
        lines.next().map(str::to_owned)
    } else {
        said(&top, &["symbolic-ref", "--quiet", "--short", "HEAD"])
    };
    Some(Head { top, branch: branch.filter(|branch| branch != "HEAD"), born })
}

/// What the repository at `top` is called: the last part of its `origin`
/// remote's address, as `noema-deck`, else its folder's name. Asked once.
fn name(top: &Path) -> String {
    static NAMES: LazyLock<Mutex<HashMap<PathBuf, String>>> = LazyLock::new(Mutex::default);
    if let Some(name) = NAMES.lock().get(top) {
        return name.clone();
    }
    let remote = said(top, &["remote", "get-url", "origin"]);
    let named = remote
        .as_deref()
        .and_then(|url| url.trim_end_matches('/').rsplit(['/', ':']).next())
        .map(|name| name.trim_end_matches(".git").to_owned())
        .filter(|name| !name.is_empty());
    let name = named.unwrap_or_else(|| {
        top.file_name()
            .map_or_else(|| top.display().to_string(), |name| name.to_string_lossy().into_owned())
    });
    NAMES.lock().insert(top.to_owned(), name.clone());
    name
}

/// The branch work in `top` starts from: the remote's default, else `main`
/// or `master`.
fn default_branch(top: &Path) -> Option<String> {
    if let Some(remote) =
        said(top, &["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"])
    {
        return Some(remote);
    }
    ["main", "master"]
        .into_iter()
        .find(|name| said(top, &["rev-parse", "--verify", "--quiet", name]).is_some())
        .map(Into::into)
}

/// The commit `base` compares against, none for the index or before the
/// first commit, and for [`Base::Branch`] the branch the work left, when
/// where it left was found.
fn compared(top: &Path, born: bool, base: Base) -> (Option<String>, Option<String>) {
    if !born || base == Base::Unstaged {
        return (None, None);
    }
    if base == Base::Branch {
        let fork = default_branch(top)
            .and_then(|branch| Some((said(top, &["merge-base", "HEAD", &branch])?, branch)));
        if let Some((fork, branch)) = fork {
            return (Some(fork), Some(branch));
        }
    }
    (Some("HEAD".into()), None)
}

/// The changes of the repository holding `folder` against `base`, each
/// counted in lines, with the files Git does not track yet where the base
/// takes in the work tree.
pub(super) fn changes(folder: &Path, base: Base) -> Result<Changes> {
    let Some(Head { top, branch, born }) = head(folder) else {
        return Ok(Changes { base, ..Changes::default() });
    };
    let (commit, against) = compared(&top, born, base);
    let mut args = vec!["diff", "--raw", "--numstat", "-z", "-M", "--ignore-submodules=dirty"];
    let commit = match base {
        // Before the first commit, Git compares the index with nothing itself.
        Base::Staged => {
            args.push("--cached");
            commit
        }
        Base::Unstaged => None,
        // Before it, the work tree is compared with an empty tree, whose ID
        // depends on the repository's hash.
        Base::Uncommitted | Base::Branch => {
            commit.or_else(|| said(&top, &["hash-object", "-t", "tree", "/dev/null"]))
        }
    };
    args.extend(commit.as_deref());
    let mut files = parse_diff(&run(&top, &args)?);
    if base != Base::Staged {
        let untracked = run(&top, &["ls-files", "--others", "--exclude-standard", "-z"])?;
        files.extend(
            fields(&untracked).map(|name| change(name.into_owned(), None, Kind::Untracked)),
        );
    }
    let more = files.len().saturating_sub(CHANGES_MOST);
    files.truncate(CHANGES_MOST);
    for change in &mut files {
        let path = top.join(&change.path);
        change.stamp = stamp(&path);
        if change.kind == Kind::Untracked {
            change.added = lines_in(&path);
            change.removed = change.added.map(|_| 0);
        }
    }
    Ok(Changes {
        root: Some(top.display().to_string()),
        name: Some(name(&top)),
        branch,
        base,
        against,
        files,
        more,
        written: None,
    })
}

/// The changes in `diff --raw --numstat -z` output: for each file a record of
/// its modes, IDs and status letter, then its path, or for a rename the old
/// path and the new; after them its lines added and removed, dashes for what
/// is not text, a renamed one's paths following an empty one.
fn parse_diff(output: &[u8]) -> Vec<Change> {
    let mut files = Vec::new();
    let mut counts = HashMap::new();
    let mut fields = fields(output);
    while let Some(field) = fields.next() {
        if let Some(record) = field.strip_prefix(':') {
            let Some(path) = fields.next().map(Cow::into_owned) else { break };
            let kind = match record.rsplit(' ').next().and_then(|status| status.chars().next()) {
                Some('R') => {
                    let Some(to) = fields.next() else { break };
                    files.push(change(to.into_owned(), Some(path), Kind::Renamed));
                    continue;
                }
                Some('A') => Kind::Added,
                Some('D') => Kind::Deleted,
                Some('U') => Kind::Conflicted,
                _ => Kind::Modified,
            };
            files.push(change(path, None, kind));
        } else {
            let mut parts = field.splitn(3, '\t');
            let (Some(added), Some(removed), Some(path)) =
                (parts.next(), parts.next(), parts.next())
            else {
                continue;
            };
            let path = if path.is_empty() {
                fields.next();
                fields.next().map(Cow::into_owned).unwrap_or_default()
            } else {
                path.to_owned()
            };
            counts.insert(path, (added.parse().ok(), removed.parse().ok()));
        }
    }
    for change in &mut files {
        if let Some(&(added, removed)) = counts.get(&change.path) {
            (change.added, change.removed) = (added, removed);
        }
    }
    files
}

fn change(path: String, from: Option<String>, kind: Kind) -> Change {
    Change { path, from, kind, added: None, removed: None, stamp: None }
}

/// How many lines the text file at `path` holds, or `None` for a file that
/// is large or not text.
fn lines_in(path: &Path) -> Option<u64> {
    if std::fs::metadata(path).ok()?.len() > COUNTED_MOST {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if bytes.contains(&0) {
        return None;
    }
    let breaks = bytes.split(|&byte| byte == b'\n').count() - 1;
    let last = usize::from(!bytes.is_empty() && !bytes.ends_with(b"\n"));
    u64::try_from(breaks + last).ok()
}

/// Marks the entries each listing's repository ignores, asking each
/// repository once, from its top folder. Each name goes as `./` and its path
/// from there, so one starting with `:` is not read as a pathspec's magic.
/// Folders in no repository have none ignored.
pub(super) fn mark_ignored(listings: &mut [Listing]) {
    // Each entry asked about, by the top folder asked, with where it is listed.
    let mut asked: HashMap<PathBuf, Vec<(String, usize, usize)>> = HashMap::new();
    for (at, listing) in listings.iter().enumerate() {
        // Git refuses a path that leads through a link, so the folder is taken as it really is.
        let Ok(folder) = Path::new(&listing.folder).canonicalize() else { continue };
        let Some(top) = top_of(&folder) else { continue };
        let within = Path::new(".").join(folder.strip_prefix(top).unwrap_or(Path::new("")));
        let names = asked.entry(top.to_owned()).or_default();
        for (entry, item) in listing.entries.iter().enumerate() {
            names.push((within.join(&item.name).display().to_string(), at, entry));
        }
    }
    for (top, names) in asked {
        let input: Vec<u8> = names.iter().flat_map(|(name, ..)| name.bytes().chain([0])).collect();
        let Ok(output) = git(&top, &["check-ignore", "-z", "--stdin"], Some(&input)) else {
            continue;
        };
        let ignored: HashSet<Cow<str>> = fields(&output.stdout).collect();
        for (name, at, entry) in &names {
            if ignored.contains(name.as_str()) {
                listings[*at].entries[*entry].ignored = true;
            }
        }
    }
}

/// A file's bytes as one version holds them, and as another does.
type Versions = (Option<Vec<u8>>, Option<Vec<u8>>);

/// Where the file at `path` sits in its repository: the top folder and the
/// file's name from there. A file whose folders are gone is placed from the
/// nearest folder still there.
fn placed(path: &Path) -> Result<Option<(PathBuf, String)>> {
    let Some(folder) = path.ancestors().skip(1).find(|folder| folder.is_dir()) else {
        return Ok(None);
    };
    let Some(top) = root(folder) else { return Ok(None) };
    // The top folder Git names is the real one, whatever links led here.
    let real = folder.canonicalize()?.join(path.strip_prefix(folder)?);
    let inside = real.strip_prefix(top.canonicalize()?);
    let named = inside.context("The file is outside its repository")?.display().to_string();
    Ok(Some((top, named)))
}

/// The file at `path` as `base` compares it: its bytes before, under its old
/// name `from` if it was renamed, or `None` when it is new there; and for
/// [`Base::Staged`] its bytes in the index after, since the work tree is not
/// what is compared then.
pub(super) fn versions(path: &Path, from: Option<&str>, base: Base) -> Result<Versions> {
    let Some((top, now)) = placed(path)? else { return Ok((None, None)) };
    let before = from.unwrap_or(&now);
    // `cat-file` refuses what is not a file, as a folder at that commit.
    let blob = |spec: String| -> Result<Option<Vec<u8>>> {
        let output = git(&top, &["cat-file", "blob", &spec], None)?;
        Ok(output.status.success().then_some(output.stdout))
    };
    if base == Base::Unstaged {
        return Ok((blob(format!(":{before}"))?, None));
    }
    let born = said(&top, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_some();
    let (commit, _) = compared(&top, born, base);
    let old = commit.map(|commit| blob(format!("{commit}:{before}"))).transpose()?.flatten();
    let new = if base == Base::Staged { blob(format!(":{now}"))? } else { None };
    Ok((old, new))
}

/// The repositories a view can compare in: the one holding `folder`, those
/// holding `more` files, as a session's agent wrote, and each one's linked
/// worktrees.
pub(super) fn repos(folder: &Path, more: &[PathBuf]) -> Vec<Repo> {
    let mut tops: Vec<PathBuf> = root(folder).into_iter().collect();
    let folders: BTreeSet<&Path> = more.iter().filter_map(|path| path.parent()).collect();
    for top in folders.into_iter().filter_map(top_of) {
        if !tops.iter().any(|known| known == top) {
            tops.push(top.to_owned());
        }
    }
    let mut repos: Vec<Repo> = Vec::new();
    for top in tops {
        let Some(listed) = said(&top, &["worktree", "list", "--porcelain"]) else { continue };
        let called = name(&top);
        for mut repo in parse_worktrees(&listed) {
            if !repos.iter().any(|known| known.root == repo.root) {
                repo.name.clone_from(&called);
                repos.push(repo);
            }
        }
    }
    repos
}

/// The worktrees in `git worktree list --porcelain` output; the first is the
/// repository's own folder.
fn parse_worktrees(output: &str) -> Vec<Repo> {
    let mut repos = Vec::new();
    for block in output.split("\n\n").filter(|block| !block.trim().is_empty()) {
        let mut root = None;
        let mut branch = None;
        for line in block.lines() {
            if let Some(path) = line.strip_prefix("worktree ") {
                root = Some(path.to_owned());
            } else if let Some(name) = line.strip_prefix("branch refs/heads/") {
                branch = Some(name.to_owned());
            }
        }
        if let Some(root) = root {
            let worktree = !repos.is_empty();
            repos.push(Repo { root, name: String::new(), branch, worktree });
        }
    }
    repos
}

/// Every file under `folder`, from there: those Git tracks or would, in a
/// repository, else every file but those in hidden folders. Answers how many
/// were left out of a very large folder.
pub(super) fn names(folder: &Path) -> (Vec<String>, usize) {
    let mut names = Vec::new();
    match run(folder, &["ls-files", "--cached", "--others", "--exclude-standard", "-z"]) {
        Ok(output) => {
            names.extend(fields(&output).map(Cow::into_owned));
            // A file left unmerged is listed once for each side.
            names.dedup();
        }
        Err(_) => walk(folder, Path::new(""), &mut names),
    }
    let more = names.len().saturating_sub(NAMES_MOST);
    names.truncate(NAMES_MOST);
    (names, more)
}

/// The files under `folder`/`within`, leaving out hidden folders and Node's
/// packages, until there are more than can be listed.
fn walk(folder: &Path, within: &Path, names: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(folder.join(within)) else { return };
    for entry in entries.filter_map(Result::ok) {
        if names.len() > NAMES_MOST {
            return;
        }
        let name = entry.file_name();
        let Some(text) = name.to_str() else { continue };
        let path = within.join(text);
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => {
                if !text.starts_with('.') && text != "node_modules" {
                    walk(folder, &path, names);
                }
            }
            Ok(_) => names.push(path.display().to_string()),
            Err(_) => {}
        }
    }
}

/// Where `text` occurs under `folder`, in either case, in the files Git
/// tracks or would, or in every file outside a repository; the first
/// [`MATCHES_MOST`] places.
pub(super) fn grep(folder: &Path, text: &str) -> Result<(Vec<Match>, bool)> {
    let inside = if top_of(folder).is_some() { "--untracked" } else { "--no-index" };
    let args = ["grep", "-n", "-I", "-F", "-i", "--null", "--no-color", inside, "-e", text];
    let mut child = command(folder, &args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("Run git")?;
    let stdout = child.stdout.take().context("Run git")?;
    let mut found = Vec::new();
    let mut more = false;
    for line in BufReader::new(stdout).split(b'\n').map_while(Result::ok) {
        if found.len() == MATCHES_MOST {
            more = true;
            break;
        }
        let mut parts = line.splitn(3, |&byte| byte == 0);
        let (Some(path), Some(number), Some(said)) = (parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        let Some(line) = std::str::from_utf8(number).ok().and_then(|number| number.parse().ok())
        else {
            continue;
        };
        let said: String = String::from_utf8_lossy(said).trim().chars().take(240).collect();
        found.push(Match { path: String::from_utf8_lossy(path).into_owned(), line, text: said });
    }
    let _ = child.kill();
    let _ = child.wait();
    Ok((found, more))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn run(folder: &Path, args: &[&str]) -> Result<()> {
        let output = git(folder, args, None)?;
        anyhow::ensure!(output.status.success(), "git {args:?} failed");
        Ok(())
    }

    /// Commits everything in `top`, whatever the person's own settings ask of a commit.
    fn commit(top: &Path, message: &str) -> Result<()> {
        run(top, &["add", "."])?;
        let quiet = [
            "-c",
            "user.name=Deck",
            "-c",
            "user.email=deck@example.com",
            "-c",
            "commit.gpgSign=false",
            "-c",
            "core.hooksPath=/dev/null",
        ];
        run(top, &[&quiet[..], &["commit", "-q", "-m", message]].concat())
    }

    #[test]
    fn a_diff_reads_every_kind_of_change_with_its_lines() {
        let output = concat!(
            ":100644 100644 a b M\0src/main.rs\0:000000 100644 0 c A\0new file.md\0",
            ":100644 000000 d 0 D\0gone.txt\0:100644 100644 e e R100\0docs/before.md\0docs/after.md\0",
            ":000000 000000 0 0 U\0both.rs\0:100644 100644 f g M\0picture.png\0",
            "3\t1\tsrc/main.rs\0",
            "1\t0\tnew file.md\0",
            "2\t0\t\0docs/before.md\0docs/after.md\0",
            "-\t-\tpicture.png\0",
        );
        let seen: Vec<_> = parse_diff(output.as_bytes())
            .into_iter()
            .map(|change| (change.path, change.from, change.kind, change.added))
            .collect();
        assert_eq!(
            seen,
            [
                ("src/main.rs".into(), None, Kind::Modified, Some(3)),
                ("new file.md".into(), None, Kind::Added, Some(1)),
                ("gone.txt".into(), None, Kind::Deleted, None),
                ("docs/after.md".into(), Some("docs/before.md".into()), Kind::Renamed, Some(2)),
                ("both.rs".into(), None, Kind::Conflicted, None),
                ("picture.png".into(), None, Kind::Modified, None),
            ]
        );
    }

    #[test]
    fn worktrees_list_the_repository_first() {
        let listed = "worktree /code/app\nHEAD abc\nbranch refs/heads/main\n\nworktree /code/app-fix\nHEAD def\nbranch refs/heads/fix\n\nworktree /code/app-old\nHEAD 123\ndetached\n";
        let repos = parse_worktrees(listed);
        let seen: Vec<_> = repos
            .iter()
            .map(|repo| (repo.root.as_str(), repo.branch.as_deref(), repo.worktree))
            .collect();
        assert_eq!(
            seen,
            [
                ("/code/app", Some("main"), false),
                ("/code/app-fix", Some("fix"), true),
                ("/code/app-old", None, true)
            ]
        );
    }

    #[test]
    fn ignored_entries_are_marked_from_each_repository() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let top = folder.path().canonicalize()?;
        run(&top, &["init", "-q"])?;
        fs::write(top.join(".gitignore"), "build/\n*.log\n")?;
        fs::create_dir(top.join("build"))?;
        // Many long names, more than a pipe holds, and one Git would read as magic.
        fs::create_dir(top.join("many"))?;
        for at in 0..1500 {
            fs::write(top.join("many").join(format!("{at:0>120}.log")), "")?;
        }
        fs::write(top.join(":odd"), "")?;
        let mut listings = [super::super::list(&top), super::super::list(&top.join("many"))];
        mark_ignored(&mut listings);
        let ignored =
            |listing: &Listing| listing.entries.iter().filter(|entry| entry.ignored).count();
        let names: Vec<_> = listings[0]
            .entries
            .iter()
            .filter(|entry| entry.ignored)
            .map(|entry| &entry.name)
            .collect();
        assert_eq!(names, ["build"]);
        assert_eq!(ignored(&listings[1]), 1500);
        Ok(())
    }

    #[test]
    fn a_repository_reports_changes_against_each_base() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let top = folder.path().canonicalize()?;
        run(&top, &["init", "-q", "-b", "main"])?;
        fs::write(top.join(".gitignore"), "build/\n")?;
        fs::write(top.join("note.md"), "one\n")?;
        commit(&top, "First")?;
        run(&top, &["checkout", "-q", "-b", "work"])?;
        fs::write(top.join("done.md"), "done\n")?;
        commit(&top, "Second")?;
        fs::write(top.join("note.md"), "one\ntwo\n")?;
        fs::write(top.join("staged.md"), "a\n")?;
        run(&top, &["add", "staged.md"])?;
        fs::write(top.join("new.md"), "a\nb\nc")?;
        fs::create_dir(top.join("build"))?;

        let seen = |base| -> Result<Vec<(String, Kind, Option<u64>)>> {
            Ok(changes(&top, base)?
                .files
                .into_iter()
                .map(|change| (change.path, change.kind, change.added))
                .collect())
        };
        let uncommitted = changes(&top, Base::Uncommitted)?;
        assert_eq!(uncommitted.root.as_deref(), Some(top.display().to_string().as_str()));
        assert_eq!(uncommitted.branch.as_deref(), Some("work"));
        assert_eq!(
            seen(Base::Uncommitted)?,
            [
                ("note.md".into(), Kind::Modified, Some(1)),
                ("staged.md".into(), Kind::Added, Some(1)),
                ("new.md".into(), Kind::Untracked, Some(3))
            ]
        );
        assert_eq!(seen(Base::Staged)?, [("staged.md".into(), Kind::Added, Some(1))]);
        assert_eq!(
            seen(Base::Unstaged)?,
            [
                ("note.md".into(), Kind::Modified, Some(1)),
                ("new.md".into(), Kind::Untracked, Some(3))
            ]
        );
        let branch = changes(&top, Base::Branch)?;
        assert_eq!(branch.against.as_deref(), Some("main"));
        assert!(
            branch
                .files
                .iter()
                .any(|change| change.path == "done.md" && change.kind == Kind::Added),
            "the commit on the branch counts"
        );

        assert_eq!(
            versions(&top.join("note.md"), None, Base::Uncommitted)?.0.as_deref(),
            Some(b"one\n" as &[u8])
        );
        assert_eq!(versions(&top.join("new.md"), None, Base::Uncommitted)?.0, None);
        assert_eq!(
            versions(&top.join("staged.md"), None, Base::Staged)?,
            (None, Some(b"a\n".to_vec()))
        );
        assert_eq!(versions(&top.join("done.md"), None, Base::Branch)?.0, None);
        // A file whose folder is gone is still found where it was.
        fs::create_dir(top.join("old"))?;
        fs::write(top.join("old/kept.md"), "kept\n")?;
        commit(&top, "Third")?;
        fs::remove_dir_all(top.join("old"))?;
        assert_eq!(
            versions(&top.join("old/kept.md"), None, Base::Uncommitted)?.0.as_deref(),
            Some(b"kept\n" as &[u8])
        );
        run(&top, &["checkout", "-q", "--", "old"])?;

        let mut names = names(&top).0;
        names.sort();
        assert_eq!(
            names,
            [".gitignore", "done.md", "new.md", "note.md", "old/kept.md", "staged.md"]
        );
        let (found, more) = grep(&top, "TWO")?;
        assert_eq!(
            (found, more),
            (vec![Match { path: "note.md".into(), line: 2, text: "two".into() }], false)
        );
        assert_eq!(repos(&top, &[])[0].root, top.display().to_string());
        assert_eq!(
            changes(&std::env::temp_dir().join("noema-deck-nowhere"), Base::Uncommitted)?,
            Changes::default()
        );
        Ok(())
    }
}
