# Architecture

How Deck is built. [Design](design.md) says what it does.

## Crates

```mermaid
flowchart LR
    UI["ui/: map, lists, terminals, side panel, monitor and settings"] -->|map, pane, files, usage, limits, search, monitor, hosts| APP["noema-deck: desktop window"]
    UI -->|/map, /pane, /files, /usage, /limits, /search, /monitor, /hosts| CLI["noema-deck-cli: commands and local server"]
    APP --> CLI
    APP --> CORE["noema-deck-core"]
    CLI --> CORE
    CORE --> S["SQLite store"]
    CORE --> A["Claude Code, Codex and Antigravity: session files and CLIs"]
    CORE --> K["Keepers: one process per pane, on a pseudoterminal"]
    CORE --> G["Files and git"]
    CORE --> H["Hosts: the person's own ssh"]
```

| Part | Role |
| --- | --- |
| `noema-deck-core` | Everything Deck knows and does. No window, no arguments, no printing. |
| `noema-deck-cli` | The commands, what they print, and a local server that gives the interface to a browser. |
| `noema-deck` | The Tauri window. Given a command, it hands it to the CLI library, so one program is both the app and the command-line tool. |
| `ui/` | HTML, CSS and TypeScript with no framework, which Vite builds into `ui/dist`. In `ui/src`, `app.ts` sends requests and fills the lists, `map.ts` runs the map and hands its drawing to the theme's painter, `theme.ts` and `settings.ts` put on and change the look, `status.ts` reads what the programs in panes say they are doing, `side.ts` runs the side panel, with `changes.ts` and `browse.ts` for its two sections and `panel.ts` for what they share, `editor.ts` its editor, and `markdown.ts` its Markdown with `extend.ts` for what Obsidian and Pandoc add, `math.ts` for TeX and `diagram.ts` for Mermaid, each loaded when first needed, `monitor.ts` draws the Monitor view, `hosts.ts` the hosts in the list, the palette that connects to one and their page of Settings, `usage.ts` draws the Usage and Profile pages of Settings, `profile.ts` keeps the name and picture, `keys.ts` holds the shortcuts, `types.ts` mirrors what the core answers, `turn.ts` turns a program's colours over for the other mode, and `xterm.ts` names the parts of xterm.js that it does not publish. `ui/public` holds what is served as written. Each theme is a folder in `ui/themes/`. |

## Core modules

| Module | Holds |
| --- | --- |
| `agent`, `agent::claude`, `agent::codex`, `agent::antigravity` | The agents, and one adapter each: list and rename sessions, and the commands that open or start one. |
| `session`, `domain` | The records Deck works with. |
| `store` | The SQLite file: tables and upgrades, domains, assignments, settings. |
| `import` | A folder tree turned into domains laid out on rings. |
| `map` | Domains, links and assignments joined with the agents' sessions. One `Request` goes in and one `Snapshot` comes out. `map::arrange` lays the domains out by depth around one centre. |
| `pane`, `pane::keep` | Terminal panes, each on a pseudoterminal that a keeper process holds. |
| `usage`, `usage::claude`, `usage::codex`, `usage::antigravity` | The tokens each agent's records hold, added up by day, model and session. `usage::limits` asks each agent how much of its plan is used. |
| `search`, `search::claude`, `search::codex`, `search::antigravity` | What was said in each session, and the sessions that hold a phrase. |
| `files`, `files::git`, `files::written`, `files::target` | Folders, files to read and save, every file's name and where text occurs, a repository's changes against a base, its worktrees, the files a session's agent wrote, and what other programs ask the window to show. |
| `records` | The agents' files, each read once and again only when it changes, on every core. `usage` and `search` both read through it. |
| `monitor`, `monitor::processes` | What the machine is doing: processors, memory, graphics, disks and network, every process, and what each pane's processes add up to. |
| `host`, `host::monitor` | The machines reached over SSH: the hosts of the person's `ssh` config and those added in Deck, the commands that open a shell or run an agent there, scripts asked of a host in the background, and a host's readings for the Monitor. |
| `fonts` | The installed typefaces, read once: which share one width, and which draw prompt icons. |
| `deck` | One running Deck: the map behind a lock, the panes, the usage as last read, and the machine's readings. |

## One request, one snapshot

The interface keeps no state of its own about domains or sessions. It sends a request and draws the snapshot that comes back. Requests go one after another, so they reach the core, and their snapshots come back, in the order sent.

```mermaid
sequenceDiagram
    participant UI as Interface
    participant D as Deck
    participant M as Map
    UI->>D: map { command: "link", args }
    D->>M: handle(request)
    M->>M: change the store
    M-->>UI: Snapshot: domains, links, sessions, missing
```

Every rule lives in the core: a refused link, a domain's count, which sessions are missing. The window and the server pass the same routes through unchanged, `map`, `pane`, `files`, `usage`, `limits`, `search`, `monitor`, `hosts` and `fonts`, so the interface behaves the same in both. A snapshot equal to the one on screen is not drawn again. An agent whose records cannot be read, say mid-update, keeps the sessions last read, so the others stay listed and Deck still starts.

## Interface

- **Local storage** holds only layout choices, such as panel widths, folded domains, and the order of the list's parts with those taken out. The panes to reopen, the appearance and the shortcuts go to the store, so they follow the store and not the web view.
- **Session rows** out of sight are not laid out, and the browser knows a row's height only while the row stays in its list. A redraw therefore keeps every row that shows the same and makes only the others, or the rows above a reader would shrink to a guess and the list would slide under them.
- **Look.** The appearance comes in the snapshot and is changed by a request, like everything else. `theme.ts` loads the theme's style sheet and takes its painter, sets the mode and typefaces on the page, and restyles the map and every terminal. `boot.js` runs before the page is drawn and puts on the last run's look from local storage, so the window does not flash the default.
- **Tooltips.** In the desktop window WebKit shows an element's title late and far from the pointer, so `tip.ts` shows titles on a card of its own. A title leaves its element only while the card stands in for it, so code that reads titles still finds them.
- **Motion.** Only opacity and transforms animate, which the compositor draws without laying anything out again. A sheet only fades: while a transform is in effect on an element, its fixed descendants are laid out in it rather than in the window, and a menu opened then would land inside the sheet.
- **Title bar.** The window's title bar is an overlay, with its buttons centred on the page's top row. The page marks the regions that drag and zoom the window. One capability file grants it those two calls, zooming the page, and the app's version, for Settings. The macOS menu bar is Tauri's own less Close Window, whose ⌘W would close the only window and every session with it; the page takes ⌘W to close a pane.

## Map drawing

The map is one canvas, because a pan or a zoom repaints every domain on every frame.

- **View and painter.** `map.ts` owns the view, its motion, hit testing, names and counts. The theme's painter draws the backdrop, links and domains. [Themes](themes.md#the-painter) gives the interface.
- **A frame only when something changed.** A still map costs nothing. A painter that prepares something slow, as Galaxy's gas, does it between frames and asks for frames only while it fades in.
- **Sharp on any screen.** The canvas is sized again when the window moves to a screen of another pixel ratio, which leaves its size alone.
- **Hit testing is arithmetic.** The domain under the pointer is the nearest one within reach. No element stands for one.

## Store

One SQLite file in the per-user application data directory, beside `limits.json`, which keeps Antigravity's last plan limits. Nothing from a session's content is stored.

| Table | Columns |
| --- | --- |
| `domain` | `id`, `name`, `x`, `y` |
| `link` | `parent`, `child` |
| `assignment` | `domain`, `agent`, `session` |
| `setting` | `name`, `value`: the last folder, the panes to reopen with their keepers and layout tree, the appearance, the shortcuts moved to other keys, the profile's name and picture, the hosts added in Deck, and the sessions Deck started on hosts |

`PRAGMA user_version` counts the upgrade steps a store has had. Opening runs the ones it lacks, and refuses a store from a newer Deck.

## Panes

A pane runs one command on a pseudoterminal: an agent on a session, or the user's login shell. A keeper holds the pseudoterminal, so the command can outlive Deck.

- **Tabs.** The page keeps the open panes as a tree: a group of tabs, or a split of parts in a row or a column, each with its share of the room. Every open pane is a tab of one group, and only the one in front is shown. The tree is kept in the store with each group's tabs and the one in front, so the next run tiles them as they were; a pane alone, as Deck kept it before it had tabs, is read as a group of one. The page builds its groups again only when a tab joins, leaves or moves; bringing another tab forward only shows and hides.
- **Keepers.** A keeper is Deck's own program started again with `--keep`, in a process group of its own, so a Control-C where Deck was started stops Deck alone. It runs the command and listens on a socket in `keep/` beside the store, a folder only the user can open, since whoever reaches a keeper can type into what it runs. Deck connects at once and stays connected; frames carry what is typed, the terminal's size and the word to stop one way, and what the program prints the other. Typing waits in a queue in the keeper, so a program that stops reading holds up neither a new size nor a stop.
- **Deck away.** When Deck quits or crashes, its connections close and the keeper reads on, so the program never waits on a full terminal. It stops the program once that is done: an agent when its last report says idle, done or failed, or when it reports nothing and has printed nothing for a minute, or says it works and has printed nothing for ten; a shell when it has the terminal back, at its prompt. One blocked on the person waits on. Until Deck first connects, the keeper waits up to thirty seconds before counting it away.
- **Found again.** Each pane is kept for the next run with its keeper's name. At the next start Deck connects to each keeper still there and the page draws what it kept: the first 64 KB the program printed, which set the terminal up, and the last 4 MB. The answers xterm.js gives to the questions in it are dropped, as the program had them long ago and would take them for typing. A keeper that has gone leaves the pane to start again on its session, as before keepers.
- **Ending.** A pane ends when its keeper does: when the terminal closes, or a second after the process exits if something it started holds the terminal open. Closing a pane stops its program.
- **Resizing.** At a new width xterm.js wraps the lines again, and the view moves: as lines join, the rows above the reader go and it slides towards the foot. So before fitting a pane, the page marks the line at the top of the view with an xterm.js marker, which follows it through the wrapping, and notes the first words in view. After fitting, it scrolls back to the mark through the buffer's own scroll, brings the scrollbar into step and draws at once, before the page paints the moved view xterm.js drew while resizing. What the program then draws again, an agent maybe the whole conversation, stays off the terminal until the program has been quiet for a tenth of a second, or for most of a second, and is written as one frame, without the program's own frame marks (mode 2026), which would end it early. A program that clears its scrollback within two seconds is held again; the clearing takes the mark, so the reader goes back to the row with the same first words nearest where they were. A reader who scrolled meanwhile stays where they went.
- **Many panes.** Any number can run. The interface keeps reading those out of sight too, which is how it knows a session is active.
- **Reading waits.** The interface asks for output and the answer comes when there is some, or after twenty seconds.
- **Writing.** Each pane has a lock of its own for writes to its keeper, so a program that stops reading holds up only its own pane.
- **Environment.** A desktop app starts without a terminal's `PATH`. Deck asks the login shell for its environment at startup, and again later if it did not answer in time, and runs every agent with it. A shell pane is a login shell, which makes that environment itself, so it starts from Deck's own, as in a terminal app: given what the profile already made, it would list every `PATH` folder twice, in another order. Every pane goes without the variables of whatever terminal started Deck, and has `TERM=xterm-256color`, `COLORTERM=truecolor` and `TERM_PROGRAM=NoemaDeck`. A program missing from that `PATH` is named as such, rather than with every folder searched.
- **State.** A program may tell its terminal what it is doing, by the [Program Status Protocol](https://www.superlogical.com/rex/docs/build/program-status), OSC 7501: idle, working, blocked on a permission, a question or a sign-in, done, or failed. It first asks whether the terminal reads such reports, and reports only once answered, so the page answers, and `status.ts` keeps each pane's reports. Deck writes nothing to an agent's settings for this and never reads the screen to guess. Claude Code 2.1.332 and Antigravity 1.5.19 were seen to ask and report, and Codex 0.172.0 to report without asking. Codex 0.171.0 sent nothing, and a pane without reports, like a shell's, goes by its output.
- **Questions.** An agent asks its terminal what it can do, and uses only what is answered. Captured on a pseudoterminal, Claude Code 2.1.332, Codex 0.172.0 and Antigravity 1.5.20 each ask which keys it tells of in full, by the [kitty keyboard protocol](https://sw.kovidgoyal.net/kitty/keyboard-protocol/); Claude Code and Antigravity ask which terminal it is (XTVERSION), and Claude Code asks about drawing a frame at once (mode 2026) only of one that named itself; Antigravity asks whether characters are measured whole (mode 2027). xterm.js 6.0.0 left the keys and the name unanswered, so in a pane each agent kept to what any terminal does. Panes answer all four: the keys and the frames through xterm.js, the name as `NoemaDeck`, and whole characters as set for good. The name is Deck's own and not xterm.js's: Claude Code treats the wheel of a terminal so named as xterm.js reports it, and a pane reports it line by line, as a native terminal does.
- **Fitting.** A terminal takes as many whole rows and columns as fit its pane's body, less its own padding and its scroll bar. The room around the text is therefore the terminal's padding: on the body it would pass for room for text, and the last row and columns would be cut off. What whole rows leave over lies above the text, so the last row sits at the pane's foot, where agents keep their status lines.
- **Wheel.** xterm.js sends a program that draws its own screen at most one step per wheel event, however far the wheel turned, and shrinks small turns further, so a long transcript in Claude Code's full-screen interface or in Codex crawled under a trackpad. The page sends instead one mouse report per line the wheel moved, to a program that asked for the mouse, or one arrow key, on the alternate screen. A shell's scrollback stays xterm.js's, and a mouse wheel glides through it.
- **Links.** ⌘-click opens a link in a pane: a web address in the browser, and a file or folder in the side panel, found from where the pane's process works now, so a shell's links follow it as it changes folder. A line and a column after a path, as `src/main.rs:12:5`, or `#L12` after a `file://` address, say where in the file. ⌥⌘-click, and any app or program, goes to the system as before. A `file://` address ends at its query or fragment, such as `#L12-L20`. An app or a program is shown in Finder rather than run, and no other kind of address opens. Programs mark links with OSC 8, which Claude Code and Antigravity do only when told the terminal shows them, so panes set `FORCE_HYPERLINK=1`; in other text the page finds web addresses, and paths that the core finds a file or folder for. The page takes the click before xterm.js passes it to a program that asked for the mouse.
- **Keys.** xterm.js sends nothing for ⌘← and ⌘→ and odd sequences for ⌥← and ⌥→, so the page sends what Ghostty and Terminal send: `^A` and `^E`, `ESC b` and `ESC f`, `^U` for ⌘⌫, `^K` for ⌘⌦ and `ESC d` for ⌥⌦. ⇧⏎ sends `^J`, which a shell runs as Return and an agent takes as a line break. A program that asked to be told of keys in full hears ⇧⏎, ⌃⏎ and ⎋ from xterm.js as themselves, and ⌥⏎ from the page, as xterm.js keeps ⌥ on a Mac for the characters it composes. Keys with ⌘ never reach a program, whatever it asked, so the menu's Copy, Paste and Quit keep working, and ⌘A selects all a pane holds. ⌘K clears a pane on the main screen; a program on the alternate screen keeps what it drew. A shell opened beside a pane asks the core for that pane's working folder. The window takes files dropped from Finder and the page pastes their paths into the pane under them, escaped as Terminal escapes them, which is how Claude Code takes a dropped picture.
- **Find.** ⌘F opens a bar over the pane that finds with xterm.js's search add-on, ignoring case unless the text has a capital. Its marks are decorations, which xterm.js counts as proposed API, in solid colours mixed from the theme's accent and the terminal's ground; the add-on keeps marks it drew for the same text, so a change of colours clears them first.
- **Input methods.** Under an input method, as when typing Chinese, WebKit hands a character typed with ⇧, such as + or ？, to the page before its key. xterm.js 6.0.0 dropped it, and 6.1 sends it. Other text a key added, xterm.js reads once a timer fires: the character of a key that composes nothing, such as a digit, and the words a composition committed with the sign that ended them. Text that came after the timer and before the key was let go would be lost, so the page notes what xterm.js read and sends what came later. That order was made with events in the self-test, and not seen from a real input method.
- **Drawing.** Each terminal is xterm.js drawing through WebGL, and through plain elements when WebGL is unavailable. Its grapheme add-on gives each character the cells agents count for it: two for an emoji, and no more for several signs that draw as one. The page answers a program's question about light and dark (mode 2031) itself.
- **Light and dark.** Claude Code follows a change only with its `auto` theme, by mode 2031, and Antigravity 1.5 not at all, so an agent started in one mode draws for it until it ends. On a change to the other, `turn.ts` turns its colours over without touching the agent: every channel of a colour moves by 255 less its largest and its smallest, which keeps the hue, swaps the distances from black and from white, and gives the colour back when done twice. The pane takes the sixteen colours of the agent's own mode turned so, with the new ground and text; the colours the agent named in full, as red, green and blue or as one of 256, are turned in the cells xterm.js holds and in each colour sequence it writes next. A sequence cut short at the end of what was read waits for its rest.

## Hosts

A host is reached with the person's own `ssh`, or `NOEMA_DECK_SSH` in tests, and nothing is installed on it.

- **Which hosts.** `~/.ssh/config` and the files it includes, to four deep, are read at each snapshot: every `Host` pattern without `*`, `?` or `!` is a host, shown with its block's `HostName`, `User` and `Port`. `Match` blocks are passed over. Deck gives `ssh` the alias and lets it resolve the rest. Hosts added in Deck are kept in the store with an address and a port. For a host of the config the store keeps a folder, whether a password is kept, and whether the person hid it; the snapshot holds hidden hosts too, marked, so Settings can show them again. A name that is not a host is taken as an address, so one can be reached before it is kept. A name or an address `ssh` would read as an option is refused, and the address comes after `--`.
- **One connection.** Every `ssh` Deck runs for a host carries `ControlMaster=auto`, `ControlPath=~/.ssh/deck-%C` and `ControlPersist=600`, so the first opens a connection the others share and that stays ten minutes after its last use, with `ServerAliveInterval=30`. The sockets lie in `~/.ssh`, which only the person can open, and whose path is short enough for a socket's name. `ssh -O check` tells whether a host's connection is open.
- **In a pane.** A shell is `ssh -t`, given a command only when it starts in a folder. An agent is `ssh -t` with a command. Either command is one word, `exec sh -c '…' deck <folder> …`, so whatever shell the person uses there reads only quoted words, and the script is `sh`'s: it changes folder, where a leading `~` is the home there, and becomes the person's own shell, as a login shell, and for an agent an interactive one, so the agent is found as it is in a terminal there. The pane is kept with its host and reopened by connecting again.
- **In the background.** A script is given to the host's `sh` on its input, with `BatchMode=yes` and eight seconds to connect, so it never asks the person for anything. A host that wants a new key accepted, or a password Deck does not keep, answers with an error that says to open a terminal on it first; once that terminal's connection is open, the background shares it. The answer is taken when `ssh` exits, not when its pipes close, as the connection it leaves open may hold them.
- **Passwords.** `host/secret.rs` keeps a host's password in the macOS Keychain, under the service `Noema Deck SSH` and the host's name, through `/usr/bin/security`, or `NOEMA_DECK_SECURITY` in tests. The command that adds it is written to the tool's input, as a command's arguments are open to every program, and the password goes as hex, which the tool gives back as written; given a password with other letters, it answers in hex of its own. The store keeps only that there is one, and the interface is told no more. For such a host `ssh` runs with `NumberOfPasswordPrompts=1`, `SSH_ASKPASS` set to Deck's own program and `SSH_ASKPASS_REQUIRE=force`, so it asks Deck, started again with the host's name in `NOEMA_DECK_ASKED`, and that answers from the Keychain only a question that ends in `password:`. Whether to trust a new host, or a key's passphrase, gets no answer, which `ssh` takes as a no. Before a pane opens on the host, the core opens the shared connection this way, so the pane's own `ssh` finds it open and asks nothing; when that fails, the pane's `ssh` asks as before. A password the host refuses is offered to it no more until it is changed, as a host may shut out an address after a few wrong ones and the monitor asks every two seconds.
- **Sessions.** Deck cannot read a host's records as it reads this machine's, so it starts there only Claude Code, with `--session-id`, and keeps the session's host, folder, title and last use in the store. The map lists these beside the agents' own, and lets one go when it leaves its last domain. Opening one runs `claude --resume` on its host. When its pane opens and when it closes, a script reads the `custom-title` and `ai-title` records of its transcript there, and Deck takes that title unless the person named the session in Deck.
- **Readings.** The `monitor` route takes a host. One script prints the host's counters, each part under a line that names it: on Linux `/proc/stat`, `loadavg`, `meminfo`, `net/dev`, `diskstats` and every process's `stat`, with `df`, `ps` for the users and `nvidia-smi` when there is one; on macOS `sysctl`, `vm_stat`, `netstat -ib`, `ioreg`, `df` and `ps`. The core keeps the last reading of each host and answers with the same `Sample` as for this machine: rates are what moved between two readings, a processor's share is its time not idle, and a process's share is the processor time it gained. Memory in use on Linux is the total less what the kernel calls available. Interfaces a container or a bridge makes, a drive's partitions and loop devices are left out. macOS keeps no count of each processor's time, so a Mac's processors are as busy as its processes together. The first reading, and one more than ten seconds after the last, is taken twice half a second apart.

The Linux part was checked against text written to the formats of `/proc`, and the macOS part by running the script on the machine this was written on. Neither was read from a real host over a real connection.

## Files

The `files` route lists folders, reads, stats and writes files, and asks Git about a repository. The side panel asks it every few seconds while it shows; nothing is watched, kept or indexed.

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

- **Git** is the person's own, run in the login shell's environment once that is known, with `GIT_OPTIONAL_LOCKS=0`, so a look never holds a lock an agent's own command needs, and without a repository's file monitor or a wish to reach into submodules. A look at the changes starts three processes: `rev-parse` for the top folder, branch and first commit, the diff, and `ls-files` for new files; a repository's name is asked once. A folder in no repository answers no changes; a Git that fails says why.
- **Folders opened from elsewhere** run no Git until the person asks, as a repository's own settings can name commands that `git diff` runs, such as a clean filter, and a page can ask Deck to open a folder it unpacked.
- **Bases.** Uncommitted compares the work tree with `HEAD`, unstaged with the index, staged the index with `HEAD`, and a branch the work tree with its merge base with the remote's default branch, else `main` or `master`, or with `HEAD` when there is none. A repository with no commit compares with an empty tree. A repository is named by its `origin` remote, else its folder.
- **What a session wrote** comes from its agent's records: Claude Code's `Edit`, `MultiEdit`, `Write` and `NotebookEdit` tool calls, with its sub-agents'; Codex's `FileChange` items and the `*** Update File:` headers of patches its tools applied, which older rollouts hold instead; Antigravity's `write_file` and `edit_file` steps. Each session's records are kept apart, and each read again only when it changes, past the lines that name no such tool. A path given from where the agent worked is taken from the session's folder.
- **Paths** may start with `~`, as a session's folder is listed.

The editor is CodeMirror 6 with `@codemirror/language-data`, which loads each language as a file of that kind first opens, and `@codemirror/merge`, whose unified view shows the text before inline. A comparison wraps its lines, so a narrow panel shows each change whole. Changes makes a file's comparison only as it scrolls near the view, and again only when the file's stamp, kind or counts change, but not for the file a Revert just wrote; a Revert writes the whole file with the stamp it was read at, one after another.

Markdown is parsed with `@lezer/markdown`, the grammar CodeMirror's Markdown support already brings, with GitHub's extensions and Deck's own for Obsidian's links, embeds, highlights, comments and tags, TeX math and footnotes, and the page is made element by element from the parse. Callouts are quotations whose first line names a kind. TeX is drawn by KaTeX with `trust` off, and diagrams by Mermaid in strict mode, which cleans every label; both load only with the first formula or diagram, so the window starts as before, though they make up most of the app's interface by size. HTML in a file is read with `DOMParser`, which runs and loads nothing, and only plain elements and a few attributes are copied from it. Links never navigate the page: a web address goes to the browser, a path opens in Deck. Pictures come through the core as `data:` addresses; one elsewhere shows as its words. Code blocks are coloured by their language's grammar.

### Opened from elsewhere

The app declares itself an editor of `public.text` at the Alternate rank, so the Finder lists it under Open With without taking any kind from another app, and claims the `noema-deck` scheme in `crates/noema-deck/Info.plist`, which the bundler merges into its own. macOS hands both to the running app, or starts it, as an `Opened` event. The window keeps the files and folders asked for, as `file://` addresses or `noema-deck://open?path=…&line=…&column=…`, and tells the page, which takes them when it starts and whenever told. Any other address is ignored. `noema-deck open` makes such an address of a path, from where it is run, and hands it to `/usr/bin/open`, or to `NOEMA_DECK_OPEN` in tests. Such a file opens without its repository's Git, as said above.

## Usage

The `usage` route answers with a `Report`: tokens by day, agent and model, and tokens by session and day. The interface picks the span and the agent itself, so changing either sends no request. The `limits` route answers with each agent's `Plan`, or one agent's: each window's name, the share used and when it starts again.

| Agent | Records read | Counted |
| --- | --- | --- |
| Claude Code | Every transcript under `projects`, sub-agents' in the session's folder included | `message.usage` of each `assistant` record, once per `message.id`: the finished part, else the one with the most output |
| Codex | Rollouts in `sessions` and `archived_sessions`, compressed or not | `last_token_usage` of each `token_count` event whose running total moved, once per time and total. Its cached input is taken out of input. The latest `rate_limits` give the plan limits |
| Antigravity | `brain/<id>/.system_generated/logs/transcript_full.jsonl` of the CLI and of the editor beside it | The tokens of each finished `PLANNER_RESPONSE` step. Its model is the step's own, else the last `Model Selection` chosen |

Tokens come in four kinds: fresh input, input read from the prompt cache, input written to it, and output, reasoning included. A file is read again only when its time or length changes, on as many threads as there are cores: Codex compresses old rollouts, and in a release build the first reading of 2.3 GB of them took 1.8 seconds, against 7 on one thread. Only lines that can hold tokens are parsed.

Claude Code's and Codex's records were read from the versions named below. Antigravity's token fields follow cc-switch's reader, as no conversation on the machine they were tested on had any.

| Agent | Plan limits |
| --- | --- |
| Claude Code | `claude -p /usage`, with no tools, settings or saved session, answered by Claude Code itself without a model. It keeps the answer in `.claude.json` as `cachedUsageUtilization`, whose `limits` Deck reads when it is for the account signed in |
| Codex | `rate_limits` of the latest `token_count` event. A window whose reset has passed was not used since |
| Antigravity | `agy --print /usage --output-format json`: each model group's `5h` and `weekly` buckets, with the share remaining |

Claude Code and Antigravity are asked at most every two minutes and given 45 seconds, each in the login shell's environment, as a pane is: cut off from the proxy the shell sets, `agy` took 31 seconds to answer rather than 5. `agy` leaves a process behind that holds its output open, so what it printed is taken as it comes, not at the end of the pipe. An agent being asked never holds up reading what is already known.

So the pages open on figures at hand:

- **At start**, Deck reads the agents' records and asks both agents in the background. A later reading rereads only the files that changed, in about a tenth of a second.
- **Antigravity's last answer** is kept in `limits.json` beside the store, as `agy` keeps none. Claude Code keeps its own.
- **Each card** asks its own agent, and takes the answer as it comes, showing the last one until then.
- **The desktop window** runs every command on the runtime's threads for blocking work. On its few workers, a handful of panes waiting up to twenty seconds for output would leave every other request in line.

## Search

The `search` route takes a phrase and answers with the sessions in which it was said: each one's key, how often, and the first place, as the text before it, the phrase as written, and the text after.

| Agent | Text read |
| --- | --- |
| Claude Code | `user` and `assistant` records of a session's transcript: a message that is a string, and the `text` blocks of one in blocks. Records marked `isMeta`, tools' results, reasoning and sub-agents' transcripts are left out |
| Codex | `user` and `assistant` messages of a rollout a person can resume, without the context and instructions Codex sends as the person's |
| Antigravity | The content of `USER_INPUT` and `PLANNER_RESPONSE` steps |

- **Kept in memory.** What was said is a small part of a record: 25 MB of 2.3 GB on the machine this was written on. It is read when a search box is first entered, in a little over a second there, and a file is read again only when it changes. Nothing is written to disk.
- **Matching.** A phrase matches as typed, with the letters A to Z in either case, and a search over everything takes a few hundredths of a second. Two characters are the fewest looked for.
- **Lines.** Codex writes a record's kind first, so only the head of a line is looked at to tell a message from megabytes of a tool's output.
- **In the interface**, a title matches at once and what was said follows when typing pauses, so the list never waits for the core.

Antigravity's steps were read from conversations that held no reply, so the field its answers lie in is taken to be the one its prompts use.

## Monitor

The `monitor` route answers with a `Sample`: the machine as of one reading, or a [host](#hosts)'s. Nothing is read until the view asks, which it does every two seconds while it shows.

| Part | Read from |
| --- | --- |
| Processors, load, memory, swap | The `sysinfo` crate. Memory in use is its used figure: programs' own pages, wired pages and the compressor's. The total less what it calls available would pass every page in use for free |
| Graphics | `sysinfo`: the share of time the graphics processor is busy, as its driver reports it |
| Network | `sysinfo`, over the interfaces with a hardware address. A tunnel's traffic is counted again on the interface that carries it, and the loopback's never leaves |
| Disks | `sysinfo`. Every volume of a drive reports the drive's traffic, so the busiest volume speaks for the machine. A volume mounted in two parts is listed once |
| Processes | `ps -A -o pid=,ppid=,user=,rss=,time=,comm=`, and the kernel's count of each process's footprint through the `libproc` crate |

- **Rates.** A reading covers the time since the one before, and a rate is the average over it. A reading more than ten seconds after the last starts afresh and measures for half a second, so the first figures back are current, not an average over the time the view was away. One asked for sooner than half a second after the last waits until then, and a volume mounted since the last reading reports no traffic until the next.
- **Processes.** macOS tells a program nothing about other users' processes, the window server and the system's services among them, but `ps` may read them all. It reports the processor time each has used to a hundredth of a second, and a process's share is what it gained between two readings.
- **Memory.** `ps` knows only the part of a process resident in memory, which leaves out what the system compressed or swapped out: on the machine this was written on, a language server read 5 MB there against a footprint of 1.3 GB. The kernel tells the footprint, the figure Activity Monitor shows, only of the reader's own processes, which covers everything in a pane. Another user's process keeps the resident figure and is marked partial.
- **Panes.** Each pane knows the process it runs. A process counts for a pane when that process is among its ancestors, so an agent's tools and a shell's commands count for their pane. One that outlives what started it belongs to the system from then on.
- **Rows.** A reading changes figures, seldom what there is to show, so the tables keep their rows and take new text. Made again at every reading, the rows of two tables in one redraw sent a scrolled view back to its top in the desktop window's WebKit, though not in Chrome.
- **Charts.** The interface keeps the last two minutes and draws them on canvases, a frame every fifty milliseconds, shifted one reading back so that a line's end is always between two readings. Readings more than three apart are not joined.

Read on macOS 26 on Apple silicon. Linux's `ps` reports processor time only to the second, so shares there would be coarse.

## Local server

`noema-deck serve` gives the same interface to a browser. It listens on this machine only. Because a pane can type into an agent, it answers only its own page and only JSON requests, which a page from another site cannot send. With `NOEMA_DECK_SELFTEST` set, the page runs the self-test, and the server prints its report and exits with its outcome.

## Claude Code

| Action | Interface |
| --- | --- |
| List | Transcript files, `~/.claude/projects/<project>/<session-id>.jsonl` |
| Title | Last `custom-title` record, else `ai-title`, else `last-prompt`, else the first typed prompt or command |
| Rename | Append a `custom-title` record, as `/rename` does, and keep the file's modification time |
| Folder | `cwd` of the first record that has one |
| Last activity | File modification time |
| Open | `claude --resume <id>` in the session's folder |
| Start | `claude --session-id <uuid>` with an ID Deck chooses, and `--name` when named |
| Theme | In a pane, `--settings` swaps Claude Code's theme for its light or dark counterpart to match the pane, for that run only |

Read from Claude Code 2.1.330 on macOS. The transcript format is undocumented, so Deck reads only these fields, and reads a transcript again only when its time or length has changed.

## Codex

| Action | Interface |
| --- | --- |
| List | Rollout files, `~/.codex/sessions/<year>/<month>/<day>/rollout-<time>-<id>.jsonl`, or `.jsonl.zst` once Codex has compressed them. Only sessions from the terminal, editor and desktop apps, as `codex resume` lists them, not sub-agents or non-interactive runs |
| Title | Last name for the session in `~/.codex/session_index.jsonl`, else the first prompt typed. A session with neither is empty and left out |
| Rename | Append a name to `session_index.jsonl`, where `codex resume` also finds sessions by name |
| Folder | `cwd` of the first record, `session_meta` |
| Last activity | File modification time |
| Open | `codex resume <id>` in the session's folder |
| Start | `codex` in the folder. Codex chooses the ID, so Deck holds the session under a stand-in key and takes Codex's ID once Codex lists a new session in that folder, moving its domains and its kept pane along. A name given is written once Codex has stored it |

Read from Codex 0.171.0 on macOS. `CODEX_HOME` moves the folder, as it does for Codex.

## Antigravity

| Action | Interface |
| --- | --- |
| List | Conversation summaries in the SQLite file `~/.gemini/antigravity-cli/conversation_summaries.db`, read only. Only conversations with a step and a file in `conversations/`, as `agy`'s `/resume` lists them, not sub-agents |
| Title | `title` in the conversation's annotations, `annotations/<id>.pbtxt`, else the summary's title, else the first line of the summary's `preview`, its first message. A new conversation has only the preview, so Deck recognises the session it started from its first message |
| Rename | Set `title` in the annotations, where `agy` keeps the names given to conversations and copies them into its summaries |
| Folder | First `file://` URI in the summary's `workspace_uris`, else the folder its last prompt was typed in, from `history.jsonl`. An `agy` started in another folder can write the summary again without one |
| Last activity | The later of the summary's time and the conversation file's modification time |
| Open | `agy --conversation <id>` in the conversation's folder |
| Start | `agy` in the folder. `agy` chooses the ID, so Deck follows the first new conversation in that folder, as for Codex |
| Theme | In a pane, `--settings` swaps a light or dark `colorScheme` for its counterpart to match the pane, for that run only |

Read from the Antigravity CLI, `agy` 1.5.18, on macOS. `agy` always uses that folder. `NOEMA_DECK_ANTIGRAVITY_HOME` points Deck elsewhere, for tests.
