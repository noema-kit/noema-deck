# Files

The `files` route lists folders, reads, stats and writes files, and asks Git about a repository. The side panel asks it every few seconds while it shows; nothing is watched, kept or indexed. [Design › Side panel](../design/side-panel.md) says what a person sees.

## Requests

| Request | Answer |
| --- | --- |
| `list` | Each folder's entries, folders first, up to 2,000, without `.git` and `.DS_Store`, and which of them their repository ignores, from one `git check-ignore` for each repository asked about |
| `read` | Text up to 4 MB, a picture up to 8 MB as a `data:` address, or neither for what is larger or not text: a zero byte in the first 8,000, as Git judges. Text that does not read back as the same bytes cannot be saved |
| `stat` | Each file's modification time, to the millisecond, and length |
| `write` | Saves over the file in place, keeping its permissions and links, unless its time or length differs from when it was read; then it answers `conflict` and writes nothing, unless told to `force` |
| `changes` | Against a base, one `git diff --raw --numstat -M`, with the files Git does not track yet where the work tree counts: the repository's name, its branch, and each change, its kind and lines added and removed, up to 1,000. With a session, the files its agent wrote |
| `diff` | The file before, against the base and under its old name if it was renamed, and after: in the work tree, or in the index when what is staged is compared |
| `repos` | The repository holding a folder, those holding the files a session wrote, and each one's linked worktrees |
| `names` | Every file under a folder that Git tracks or would, or every file outside hidden folders outside a repository, up to 50,000 |
| `grep` | Where text occurs, in either case, through `git grep`, the first 500 places |
| `outside` | Opens a file or folder in its own app, as a link does |

Paths may start with `~`, as a session's folder is listed.

## Git

- **Git** is the person's own, run in the login shell's environment once that is known, with `GIT_OPTIONAL_LOCKS=0`, so a look never holds a lock an agent's own command needs, and without a repository's file monitor or a wish to reach into submodules. A look at the changes starts three processes: `rev-parse` for the top folder, branch and first commit, the diff, and `ls-files` for new files; a repository's name is asked once. A folder in no repository answers no changes; a Git that fails says why.
- **Folders opened from elsewhere** run no Git until the person asks, as a repository's own settings can name commands that `git diff` runs, such as a clean filter, and a page can ask Deck to open a folder it unpacked.
- **Bases.** Uncommitted compares the work tree with `HEAD`, unstaged with the index, staged the index with `HEAD`, and a branch the work tree with its merge base with the remote's default branch, else `main` or `master`, or with `HEAD` when there is none. A repository with no commit compares with an empty tree. A repository is named by its `origin` remote, else its folder.

## What a session wrote

What a session wrote comes from its agent's records:

- Claude Code's `Edit`, `MultiEdit`, `Write` and `NotebookEdit` tool calls, with its sub-agents';
- Codex's `FileChange` items and the `*** Update File:` headers of patches its tools applied, which older rollouts hold instead;
- Antigravity's `write_file` and `edit_file` steps.

Each session's records are kept apart, and each read again only when it changes, past the lines that name no such tool. A path given from where the agent worked is taken from the session's folder.

## Web

The `pane` route's `served` answers the ports that a pane's process, and everything started under it, listen on: `ps -A -o pid=,ppid=` gives the processes under it, and `lsof -nP -iTCP -sTCP:LISTEN -Fpn` what each listens on, in about a tenth of a second, asked while Web shows. The workspace forbids `unsafe`, which reading a socket's TCP state through `libproc` would take. The window's content security policy lets a frame show `localhost` and `127.0.0.1` on any port, over HTTP or HTTPS, and nothing else.

## Editor

The editor is CodeMirror 6 with `@codemirror/language-data`, which loads each language as a file of that kind first opens, and `@codemirror/merge`, whose unified view shows the text before inline. A comparison wraps its lines, so a narrow panel shows each change whole. Changes makes a file's comparison only as it scrolls near the view, and again only when the file's stamp, kind or counts change, but not for the file a Revert just wrote; a Revert writes the whole file with the stamp it was read at, one after another.

Live preview is the same editor with `@codemirror/lang-markdown` and Deck's Markdown extensions. `live.ts` draws each element of the parse in place from a state field, which may stand a formula or a picture in for whole lines, and leaves an element's marks shown where the selection touches it; a move of the cursor alone draws again only the blocks it left and entered. Front matter at the head stays as written.

## Markdown

Markdown is parsed with `@lezer/markdown`, the grammar CodeMirror's Markdown support already brings, with GitHub's extensions and Deck's own for Obsidian's links, embeds, highlights, comments and tags, TeX math and footnotes, and the page is made element by element from the parse. Callouts are quotations whose first line names a kind.

TeX is drawn by KaTeX with `trust` off, and diagrams by Mermaid in strict mode, which cleans every label; both load only with the first formula or diagram, so the window starts as before, though they make up most of the app's interface by size.

HTML in a file is read with `DOMParser`, which runs and loads nothing, and only plain elements and a few attributes are copied from it. Links never navigate the page: a web address goes to the browser, a path opens in Deck. Pictures come through the core as `data:` addresses; one elsewhere shows as its words. Code blocks are coloured by their language's grammar.

## Opened from elsewhere

The app declares itself an editor of `public.text` at the Alternate rank, so the Finder lists it under Open With without taking any kind from another app, and claims the `noema-deck` scheme in `crates/noema-deck/Info.plist`, which the bundler merges into its own. macOS hands both to the running app, or starts it, as an `Opened` event.

The window keeps the files and folders asked for, as `file://` addresses or `noema-deck://open?path=…&line=…&column=…`, and tells the page, which takes them when it starts and whenever told. Any other address is ignored. `noema-deck open` makes such an address of a path, from where it is run, and hands it to `/usr/bin/open`, or to `NOEMA_DECK_OPEN` in tests. Such a file opens without its repository's Git, as [Git](#git) says.
