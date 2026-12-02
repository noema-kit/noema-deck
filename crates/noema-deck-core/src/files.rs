//! Files and folders as the side panel shows them: a folder's entries, a file
//! to read and save, every file's name and where text occurs, the changes of
//! the repository a pane works in against a base, each with its text before,
//! the repositories and worktrees to compare in, and the files a session's
//! agent wrote.
//!
//! Deck keeps none of it. A file is read when asked for and written only when
//! the person saves it, and only if nothing else changed it since it was read.

mod git;
mod target;
pub(crate) mod written;

use std::{
    fs,
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

pub(crate) use self::written::Written;
pub use self::{
    git::{Base, Change, Changes, Kind, Match, Repo},
    target::Target,
};
use crate::{folder::from_label, session::SessionKey};

/// The most text an editor opens. A larger file opens in its own app.
const TEXT_MOST: u64 = 4 << 20;
/// The largest picture shown.
const PICTURE_MOST: u64 = 8 << 20;
/// The most entries a folder lists. A folder of more says how many it left out.
const ENTRIES_MOST: usize = 2000;
/// How far into a file a zero byte marks it as not text, as Git looks.
const SNIFF: usize = 8000;
/// Entries a tree never shows: Git's own folder, and the Finder's notes.
const HIDDEN: [&str; 2] = [".git", ".DS_Store"];

/// A request about files.
#[derive(Debug, Deserialize)]
#[serde(tag = "command", content = "args", rename_all = "snake_case")]
pub enum Request {
    /// The entries of each folder, folders first.
    List { folders: Vec<String> },
    /// A file's text, or its picture.
    Read { path: String },
    /// When each file last changed, to notice a change made elsewhere. A file
    /// that is gone answers null.
    Stat { paths: Vec<String> },
    /// Saves `text` to the file at `path`, which must be there. Refused, and
    /// answered with `conflict`, when the file changed since `opened`, unless
    /// `force` says to write over it.
    Write {
        path: String,
        text: String,
        opened: Option<Stamp>,
        #[serde(default)]
        force: bool,
    },
    /// The changes of the repository that holds `folder` against `base`, and
    /// with `session`, the files that session's agent wrote.
    Changes {
        folder: String,
        session: Option<SessionKey>,
        #[serde(default)]
        base: Base,
    },
    /// A changed file's text before, against `base` and under its old name
    /// `from` if it was renamed, and the file after.
    Diff {
        path: String,
        from: Option<String>,
        #[serde(default)]
        base: Base,
    },
    /// The repositories and worktrees to compare in: the one holding
    /// `folder`, and those a session's agent wrote in.
    Repos { folder: String, session: Option<SessionKey> },
    /// Every file's name under `folder`, from there.
    Names { folder: String },
    /// Where `text` occurs under `folder`, in either case.
    Grep { folder: String, text: String },
    /// Opens a file or folder in its own app, as the Finder would. An app or
    /// a program is shown in its folder rather than run.
    Outside { path: String },
}

/// The answer to a [`Request`], holding only what that request asks for.
#[derive(Debug, Default, Serialize)]
pub struct Reply {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub folders: Option<Vec<Listing>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<File>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stamps: Option<Vec<Option<Stamp>>>,
    /// Whether a save was refused because the file changed since it was opened.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conflict: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changes: Option<Changes>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff: Option<Diff>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repos: Option<Vec<Repo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub names: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matches: Option<Vec<Match>>,
    /// How many names were left out, or whether more places were found.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub more: Option<usize>,
}

/// When a file last changed, to the millisecond, and its length. A file that
/// differs in either changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    pub modified: u64,
    pub size: u64,
}

/// A folder's entries.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Listing {
    pub folder: String,
    pub entries: Vec<Entry>,
    /// How many entries were left out of a long folder.
    pub more: usize,
    /// Whether the folder is gone.
    pub missing: bool,
}

/// A file or a folder in a listing.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Entry {
    pub name: String,
    pub dir: bool,
    /// Whether the repository ignores it.
    pub ignored: bool,
}

/// A file as an editor opens it: its text, or its picture as a `data:`
/// address, or neither when it is too large or not text.
#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct File {
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub picture: Option<String>,
    pub stamp: Option<Stamp>,
    /// Whether it is neither text nor a picture.
    pub binary: bool,
    /// Whether it is too large to open.
    pub large: bool,
    /// Whether the person may save it: text that reads back as it was, in a
    /// file they can write.
    pub writable: bool,
}

/// A changed file before and after.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Diff {
    /// The text before, or `None` for a file that is new.
    pub before: Option<String>,
    /// Whether the version before is not text.
    pub binary: bool,
    /// The file after, or `None` when it was deleted: the work tree's, or the
    /// index's when what is staged is compared, which cannot be saved.
    pub file: Option<File>,
}

/// Answers a request. `written` finds the files a session wrote, and is asked
/// only for [`Request::Changes`] with a session.
pub fn handle(
    request: Request,
    written: impl FnOnce(&SessionKey) -> Result<Vec<PathBuf>>,
) -> Result<Reply> {
    let mut reply = Reply::default();
    match request {
        Request::List { folders } => {
            let mut listings: Vec<_> =
                folders.iter().map(|folder| list(&from_label(folder))).collect();
            git::mark_ignored(&mut listings);
            reply.folders = Some(listings);
        }
        // A file's path comes whole from the page, so a name ending in a space keeps it.
        Request::Read { path } => reply.file = Some(read(Path::new(&path))?),
        Request::Stat { paths } => {
            reply.stamps = Some(paths.iter().map(|path| stamp(Path::new(path))).collect());
        }
        Request::Write { path, text, opened, force } => {
            let path = Path::new(&path);
            let now = stamp(path);
            if !force && opened.is_some() && now != opened {
                reply.conflict = Some(true);
            } else {
                write(path, &text)?;
                reply.conflict = Some(false);
            }
            reply.file = Some(File {
                path: path.display().to_string(),
                stamp: stamp(path),
                writable: true,
                ..File::default()
            });
        }
        Request::Changes { folder, session, base } => {
            let mut changes = git::changes(&from_label(&folder), base)?;
            if let (Some(session), Some(root)) = (session, changes.root.clone()) {
                let root = PathBuf::from(root);
                let mut wrote: Vec<_> = written(&session)?
                    .iter()
                    .filter_map(|path| path.strip_prefix(&root).ok())
                    .map(|path| path.display().to_string())
                    .collect();
                wrote.sort();
                wrote.dedup();
                changes.written = Some(wrote);
            }
            reply.changes = Some(changes);
        }
        Request::Diff { path, from, base } => {
            reply.diff = Some(diff(Path::new(&path), from.as_deref(), base)?);
        }
        Request::Repos { folder, session } => {
            let wrote = session.map(|session| written(&session)).transpose()?.unwrap_or_default();
            reply.repos = Some(git::repos(&from_label(&folder), &wrote));
        }
        Request::Names { folder } => {
            let (names, more) = git::names(&from_label(&folder));
            (reply.names, reply.more) = (Some(names), Some(more));
        }
        Request::Grep { folder, text } => {
            let (matches, more) = git::grep(&from_label(&folder), &text)?;
            (reply.matches, reply.more) = (Some(matches), Some(usize::from(more)));
        }
        Request::Outside { path } => crate::pane::link::open(&path, &from_label("~"))?,
    }
    Ok(reply)
}

/// A folder's entries, folders first, then by name in either case, without
/// Git's own folder. [`git::mark_ignored`] marks those its repository ignores.
fn list(folder: &Path) -> Listing {
    let label = folder.display().to_string();
    let Ok(read) = fs::read_dir(folder) else {
        return Listing { folder: label, entries: Vec::new(), more: 0, missing: true };
    };
    let mut entries: Vec<Entry> = read
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            // A link counts as what it leads to, so a linked folder unfolds.
            let dir = fs::metadata(entry.path()).is_ok_and(|meta| meta.is_dir());
            Some(Entry { name, dir, ignored: false })
        })
        .filter(|entry| !HIDDEN.contains(&entry.name.as_str()))
        .collect();
    entries.sort_by_cached_key(|entry| (!entry.dir, entry.name.to_lowercase()));
    let more = entries.len().saturating_sub(ENTRIES_MOST);
    entries.truncate(ENTRIES_MOST);
    Listing { folder: label, entries, more, missing: false }
}

/// When the file at `path` last changed, and its length, or `None` when
/// nothing is there.
fn stamp(path: &Path) -> Option<Stamp> {
    let meta = fs::metadata(path).ok()?;
    let since = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some(Stamp { modified: u64::try_from(since.as_millis()).ok()?, size: meta.len() })
}

/// The file at `path` as an editor opens it.
fn read(path: &Path) -> Result<File> {
    let meta = fs::metadata(path).with_context(|| format!("Nothing is at {}", path.display()))?;
    if meta.is_dir() {
        bail!("{} is a folder", path.display());
    }
    let mut file = File { path: path.display().to_string(), stamp: stamp(path), ..File::default() };
    if let Some(kind) = picture_kind(path) {
        if meta.len() > PICTURE_MOST {
            file.large = true;
        } else {
            let bytes = fs::read(path).with_context(|| format!("Read {}", path.display()))?;
            file.picture = Some(format!("data:{kind};base64,{}", base64(&bytes)));
        }
        return Ok(file);
    }
    if meta.len() > TEXT_MOST {
        file.large = true;
        return Ok(file);
    }
    let bytes = fs::read(path).with_context(|| format!("Read {}", path.display()))?;
    match text_of(bytes) {
        Some((text, exact)) => {
            file.writable = exact && !meta.permissions().readonly();
            file.text = Some(text);
        }
        None => file.binary = true,
    }
    Ok(file)
}

/// `bytes` as text, and whether it reads back as the same bytes, or `None`
/// for what is not text: a zero byte near the start, as Git judges it.
fn text_of(bytes: Vec<u8>) -> Option<(String, bool)> {
    if bytes[..bytes.len().min(SNIFF)].contains(&0) {
        return None;
    }
    Some(match String::from_utf8(bytes) {
        Ok(text) => (text, true),
        // Text in another encoding shows, but saving it would change it.
        Err(error) => (String::from_utf8_lossy(error.as_bytes()).into_owned(), false),
    })
}

/// Saves `text` over the file at `path`, in place, so the file keeps its
/// permissions and whatever links lead to it.
fn write(path: &Path, text: &str) -> Result<()> {
    if !path.is_file() {
        bail!("Nothing is at {}", path.display());
    }
    fs::write(path, text).with_context(|| format!("Save {}", path.display()))
}

/// The file at `path` before, as `base` compares it, under `from` if it was
/// renamed, and after: in the work tree, or in the index when what is staged
/// is compared.
fn diff(path: &Path, from: Option<&str>, base: Base) -> Result<Diff> {
    // A submodule is a folder, compared in its own repository.
    if path.is_dir() {
        return Ok(Diff { before: None, binary: true, file: None });
    }
    let (before, staged) = git::versions(path, from, base)?;
    let file = match staged {
        Some(bytes) => Some(File {
            path: path.display().to_string(),
            text: text_of(bytes).map(|(text, _)| text),
            ..File::default()
        }),
        None if base == Base::Staged => None,
        None => path.exists().then(|| read(path)).transpose()?,
    };
    let (before, binary) = match before.map(text_of) {
        Some(Some((text, _))) => (Some(text), false),
        Some(None) => (None, true),
        None => (None, false),
    };
    Ok(Diff { before, binary, file })
}

/// The media type a picture of this kind is shown as, if it is one.
pub(crate) fn picture_kind(path: &Path) -> Option<&'static str> {
    let kind = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match kind.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        // Shown as a picture, in which its scripts do not run.
        "svg" => "image/svg+xml",
        _ => return None,
    })
}

/// `bytes` in standard Base64, for a `data:` address.
pub(crate) fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = chunk
            .iter()
            .enumerate()
            .fold(0u32, |group, (at, &byte)| group | u32::from(byte) << (16 - 8 * at));
        for at in 0..4 {
            if at <= chunk.len() {
                out.push(char::from(DIGITS[(group >> (18 - 6 * at)) as usize & 63]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard() {
        let cases: [(&[u8], &str); 4] =
            [(b"", ""), (b"f", "Zg=="), (b"fo", "Zm8="), (b"foobar", "Zm9vYmFy")];
        for (bytes, encoded) in cases {
            assert_eq!(base64(bytes), encoded);
        }
    }

    #[test]
    fn a_folder_lists_folders_first_without_gits_own() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let base = folder.path();
        for dir in [".git", "src", "Docs"] {
            fs::create_dir(base.join(dir))?;
        }
        for file in ["b.txt", "A.md", ".DS_Store"] {
            fs::write(base.join(file), "")?;
        }
        let listing = list(base);
        let names: Vec<_> =
            listing.entries.iter().map(|entry| (entry.name.as_str(), entry.dir)).collect();
        assert_eq!(names, [("Docs", true), ("src", true), ("A.md", false), ("b.txt", false)]);
        assert!(list(&base.join("gone")).missing);
        Ok(())
    }

    #[test]
    fn a_file_opens_as_text_a_picture_or_neither() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let base = folder.path();
        fs::write(base.join("note.md"), "# Note\n")?;
        fs::write(base.join("data.bin"), [1, 0, 2])?;
        fs::write(base.join("dot.png"), [0x89, b'P', b'N', b'G'])?;
        fs::write(base.join("latin.txt"), [b'c', 0xe9])?;

        let note = read(&base.join("note.md"))?;
        assert_eq!((note.text.as_deref(), note.writable), (Some("# Note\n"), true));
        assert!(read(&base.join("data.bin"))?.binary);
        assert_eq!(
            read(&base.join("dot.png"))?.picture.as_deref(),
            Some("data:image/png;base64,iVBORw==")
        );
        let latin = read(&base.join("latin.txt"))?;
        assert!(latin.text.is_some() && !latin.writable, "saving would change its bytes");
        assert!(read(base).is_err());
        Ok(())
    }

    #[test]
    fn a_save_is_refused_after_a_change_made_elsewhere() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("note.md");
        fs::write(&path, "one")?;
        let opened = stamp(&path);
        let save = |text: &str, force| {
            let request = Request::Write {
                path: path.display().to_string(),
                text: text.into(),
                opened,
                force,
            };
            handle(request, |_| Ok(Vec::new())).map(|reply| reply.conflict)
        };
        assert_eq!(save("second", false)?, Some(false));
        // That save changed its length, as another program's change would.
        assert_eq!(save("three", false)?, Some(true));
        assert_eq!(fs::read_to_string(&path)?, "second");
        assert_eq!(save("three", true)?, Some(false));
        assert_eq!(fs::read_to_string(&path)?, "three");
        Ok(())
    }
}
