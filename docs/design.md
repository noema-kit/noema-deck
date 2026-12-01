# Design

Deck sorts Claude Code, Codex and Antigravity sessions by domain, runs them in tabbed terminal panes beside the files they work on, on this machine or on a host over SSH, and shows what either is doing meanwhile. [Architecture](architecture.md) says how it is built.

## Principles

- **Agents own their sessions.** Deck keeps no copy of a session and adds no chat window. It stores only where each session belongs.
- **Opt in.** A session appears once it is assigned to a domain, so the map holds only work worth keeping.
- **One place for each rule.** The core decides everything. The interface sends requests and draws what comes back.
- **Fit in, don't take over.** Panes run the login shell with its own environment and say they are Deck's own terminal. The look uses installed fonts, follows the system's light and dark, and every shortcut can move.

## Model

| Record | Content |
| --- | --- |
| Domain | A stable ID, a name and a place on the map |
| Link | A parent domain and a subdomain |
| Assignment | A domain and a session, by agent and session ID |

- A domain may have several parents, and links never form a loop. Root domains have no parent, and there is no single root.
- A session may belong to several domains. A domain counts the distinct sessions in it and its subdomains.
- Deleting a domain removes its links and assignments, and moves its orphaned subdomains up to its parents. Sessions are never deleted.
- A session the agent no longer lists is marked missing and can be removed.

## Window

The session list runs down the left, and the map, the terminal or the monitor fills the rest. As in Claude's and Codex's desktop apps there is no top bar: the window's buttons and the list toggle sit at the top left, and one switch for the three views follows them. It fills the top of the list, names the views when the list is wide enough, and keeps to its icons beside the toggle when the list is hidden. The empty parts of the headers drag the window.

| Part | Content |
| --- | --- |
| Session list | New session, new shell and search; the open panes; the hosts; then every domain as a folder holding its subdomains and its sessions, newest first, each marked with its agent. Each of these three parts folds away at a click on its heading, moves when its heading is dragged above or below another, and is taken out of the list or brought back from its menu, which the heading's button and a right click open. The list keeps the order, and says how many parts are out. Your name and picture, and Settings, sit at the foot. |
| Map | Domains and links, with pan and zoom. Size follows the session count, colour follows recency over three months. |
| Domain panel | The selected domain's name, parents, subdomains and sessions. |
| Terminal | Groups of tabs, tiled in rows and columns. Every tab keeps running, in front or not. |
| Side panel | Beside the terminal: every change of the repository the active pane works in, and its files, open in tabs to read, edit or preview. |
| Monitor | The machine's processors, memory, graphics, network and disks, the open panes and the processes, or a host's. |

- **Domain tree.** A domain is a folder, empty while it has no session. A session carries its agent's logo, Claude's, OpenAI's or Antigravity's, and its time; a running one shows its [state](#sessions) in the logo's corner. A shell carries a terminal window. A domain with two parents appears under both. A search unfolds everything and keeps what matches, by name or by [what was said](#sessions). Folding is remembered.
- **Sizes.** The list, the panel and the dividers between panes drag by their edges and are remembered.
- **Tooltips.** Resting the pointer on a control shows what it does and its shortcut.
- **Motion.** A view fades in, the panel slides in, a popup settles, and the rows a domain unfolds slide out from under it. Each takes under a fifth of a second, and none moves when the system asks for less motion.
- **Keys.** As in Claude's and Codex's desktop apps, ⌘N starts a session, ⌘W closes the tab and ⇧⌘T opens it again, ⇧⌘] and ⇧⌘[ bring forward the next and previous tab, and ⌥⌘A the next session that needs you. ⌘/ lists every shortcut.
- **Zoom.** ⌘= and ⌘− draw the whole window larger or smaller, from 67% to 200%, and ⌘0 puts it back, as in Claude's desktop app. The zoom is remembered. In a browser, the browser zooms its own page.

## Map

- **Editing.** Add, rename, move, link, unlink and delete domains. Shift-drag links a parent to a subdomain. A folder path given as a name imports the folder and two levels inside it.
- **Arrange.** Root domains gather at the centre, and each level of subdomains lies on a wider ring, so distance shows depth. Each root keeps its own slice, and linked domains are drawn together. One step undoes it.
- **Assigning.** A session dropped on a domain, on the map or in the list, joins it.

## Sessions

- **New session.** Choose an agent, a domain, a folder and an optional name, and, when there are [hosts](#hosts), this Mac or one of them. The session is assigned at once, and the agent is remembered for next time. Claude Code takes the name as `--name`. Codex and Antigravity choose the session's ID themselves, so Deck follows the first new session of that agent in that folder and names it once the agent has stored it. Each stores a session at its first prompt, so one closed before then is dropped, as is one still waiting when Deck quit. While one waits, another new session of that agent in that folder is refused, as Deck could not tell the two apart.
- **Add existing.** A picker over every agent's whole history, which can show one agent only.
- **Search.** The list's search and the picker's find a session by its title, folder or agent as you type, and a moment later by what was said in it: what you typed and what the agent answered, in any letters' case. Such a session shows the first place the phrase was said beneath its title. What tools printed is not searched.
- **Titles.** The agent's own title or name, else the first prompt, else, for Claude Code, the first command, such as `/login`.
- **Renaming.** A double click on a row or a pane's title. Deck writes the name where the agent keeps it, as its own renaming does, so both agree.
- **State.** Claude Code and Antigravity say what they are doing, and Deck shows it: active while one works, waiting while it needs your permission, your answer or a sign-in, and ready once it finished out of sight. A waiting session takes the theme's warning colour, says what it waits for under the pointer, and puts a dot of that colour on the terminal button, where a ready one puts its own. Of a program that says nothing, such as Codex or a shell, Deck knows only the output: active while it writes, quiet after three seconds, and ready when it fell quiet with output nobody saw.
- **Reopening.** Open panes come back at the next start, tiled as they were. Run again restarts an ended pane in its place.
- **Quitting.** What a pane runs carries on while it has work: an agent mid-reply finishes it, one waiting for your answer waits for it, and a shell finishes its command. The pane comes back with what happened meanwhile. Agents and shells with nothing to do stop when Deck quits, and start again on their session.

## Terminal

- **Tabs.** A pane runs an agent on a session, or the login shell, and is a tab in a group. Each group has a strip: its tabs, a button for one more, then the folder and the tools of the tab in front. A tab carries its agent's logo with the session's [state](#sessions) in its corner, comes forward at a press, closes by its button or a middle click, and is renamed by a double click. A new session or shell opens as a tab beside the one in front, where that one works now. ⇧⌘] and ⇧⌘[ go through a group's tabs. A tab is as wide as its name, up to a limit, and as wide in front as behind, so nothing shifts when another comes forward. A strip too narrow for everything keeps its tabs: the folder goes first, then the buttons, then the tabs behind give way, the longer names more, down to their logos, while the one in front keeps its name; then the row scrolls, with the one in front kept in sight and the button for one more beside it.
- **Groups** tile in rows and columns. ⌘D and ⇧⌘D split the active one with a shell. ⌥⌘ and an arrow move to the group that way, and ⌘] and ⌘[ to the next and previous.
- **As in a Mac terminal**, ⌘← and ⌘→ go to the line's ends, ⌥← and ⌥→ a word along, ⌘⌫ deletes the line, ⇧⏎ breaks a line in an agent's prompt, an agent that asks hears ⌥⏎ and ⌃⏎ as themselves too, ⌘K clears the pane, ⌘F finds text in it and ⌥-drag selects even when a program has the mouse. ⌘-click opens a web address in the browser, and a file a pane names in the [side panel](#side-panel), at the line it gives, as `src/main.rs:12`; a folder shows there as a tree. ⌥⌘-click opens either in its own app instead. Files dropped on a pane come as their paths.
- **Carrying.** Drag a session from the list, or a tab, into the terminal. On a strip it goes between the tabs there; in the middle of a pane it joins that group's tabs; near a pane's edge it splits the group.
- **Closing.** A tab closes when its process exits, and its group with its last tab. One that fails within two seconds stays open, so its output can be read.
- **Resizing.** When a pane changes size, as the list shows or hides, its lines wrap again and an agent draws again; you stay on the line you were reading, and the pane shows the new drawing at once.
- **Colours.** Panes take the theme's sixteen-colour palette for the mode in view. On a light ground, text too faint to read is darkened, as VS Code does; on a dark ground, programs' colours show exactly. Programs that ask, such as Neovim, are told when Deck turns light or dark. Claude Code and Antigravity start with the light or dark theme that matches and keep it. After a change they go on working, and Deck turns their colours over: each keeps its hue and takes the lightness opposite its own, in what they have drawn and in what they draw next, and gets its own back when the mode returns. Their pane keeps a button that reopens the session in the agent's own colours for the mode.
- **Environment.** A pane gets the login shell's environment, a UTF-8 locale if the profile sets none, and `TERM_PROGRAM=NoemaDeck`. It drops the variables of the terminal Deck was started from, which would make programs speak that terminal's dialect.
- **Fonts.** Deck bundles no typeface. A prompt that draws icons needs a font that has them, such as a Nerd Font; the font menu marks these.

## Side panel

Agents write files; the side panel shows them without leaving Deck, as Claude's and Codex's desktop apps do. It sits to the right of the terminal and follows the active pane: for an agent's pane the session's own folder, for a shell the folder it is in now. Each pane's header has a **Changes** and a **Files** button, and ⇧⌘G, ⇧⌘E and ⌥⌘B show them, or the panel as it was. With both open, Changes sits above Files; the line between them and the panel's edge drag, and either section can fill the window in place of the terminal.

- **Changes** lists every changed file at once, each against a base, with the lines it added and removed: removed lines above added ones, unchanged stretches folded. The picker at the top names the repository and what is compared, as `noema-deck main → working tree`, and offers the repositories and worktrees to compare in, those the session's agent wrote in among them, and the base: uncommitted changes, unstaged, staged, or everything on the branch since it left the default one. In an agent's pane, **This session** keeps to the files that agent wrote, as its own records tell; a shell command's writes leave no such record. **Revert** on a change puts it back at once and offers Undo. A file's button, or a double click on a line, opens it in Files.
- **Files** shows the folder as a tree, faint where the repository ignores it and coloured by change, with a dot on each folder that holds one, and the files open in tabs. Its filter (⌘P) finds any file by the letters of its name; after `?` it finds text in the files, and opens a match at its line. A narrow panel shows the tree or the file, and the tree button switches.
- **A file** is highlighted by kind in the terminal palette's colours, and ⌘S saves it. A changed file also shows its changes since the last commit. Pictures show as pictures; a file too large or not text opens in its own app. A right click on a file, in the tree or among the changes, opens it, opens it in its own app, shows it in the Finder, or copies its path.
- **Markdown** shows as it reads, as GitHub and Obsidian show it: front matter as properties; tables with their alignment, task lists, footnotes and plain HTML; Obsidian's `[[links]]` to notes, found by name in the folder, embedded pictures, callouts that may fold, `==highlights==`, `#tags`, and `%%comments%%` left out; TeX math between dollars; Mermaid diagrams in the theme's colours; and code in its language's colours with a Copy button. Source edits it, and the outline jumps to a heading.
- **Changed elsewhere.** The panel looks again every few seconds while it shows. An open file an agent rewrote comes in by itself, keeping your place; one you have typed in keeps your text and offers **Reload** or **Save mine**. A save is refused if the file changed since it was read, so nothing is written over unseen. Unsaved text stays when a tab closes, marked in the tree, and comes back when it opens again.
- **Keys.** In the panel ⌘F finds in the file, or else in Files puts the keys in the filter, and ⌘W closes the file in front, or else the section, giving the keys back to the pane. Tab reaches the tree and the lists, the arrows move between their rows, and Return opens one. Every other shortcut works as anywhere else.

**Opened from elsewhere.** Deck is where files open:

- `noema-deck open src/main.rs:12` shows a file in the window at a line, or a folder as a tree, starting Deck if need be. Given a session's ID it opens the session in its agent, as before.
- The Finder lists Deck under Open With for every text file, and Get Info can make it the default for a kind.
- A `noema-deck://open?path=…&line=…` address does the same from a page or another app. It can only show a file, never run or change one.
- What another app opens shows without its repository's changes until **Compare with Git** is pressed, since a repository can name commands for Git to run.

## Hosts

A host is a machine reached over SSH. Deck runs your own `ssh` for all of it, so your keys, your agent, jump hosts and every option in `~/.ssh/config` apply. Deck keeps no key, and a password only when you give it one. Nothing is installed on a host.

- **Which hosts.** Every host your `ssh` config names, without the patterns that stand for many, and those you add in Settings with a name, an address as `user@machine`, a port and a folder. A host added in Deck is deleted there, and Undo takes that back. One the config names is changed in the config: Deck keeps a folder and a password for it, and hides it from its lists when you ask, until you show it again.
- **In the list.** Each host has a row: a click opens a shell there in a new tab, in its folder, and its mark shows while a connection is open. Its tools show the Monitor for it and a menu, which a right click opens too: a shell, a session, the Monitor, a test, editing, a copy to change, the `ssh` command to copy, disconnecting, and deleting or hiding.
- **Connect in a few keys.** ⇧⌘K opens a palette of the hosts, filtered as you type. An address typed there, as `user@machine`, can be reached without keeping it.
- **One connection.** The first `ssh` to a host opens a connection that the next ones share, and that stays ten minutes after its last use. So a second shell, a reading for the Monitor or a title read in the background starts at once and asks for no password again. A host that wants a new key accepted, or a password Deck does not keep, is first reached in a terminal, where `ssh` can ask.
- **Passwords.** A host's password, given in its form, is kept in the macOS Keychain and nowhere else. Deck gives it to `ssh` when a connection opens, in a pane or in the background, so nothing asks for it. One the host refuses is said so and not offered again until you change it. The form shows that one is kept, never which, and forgets it.
- **Shells.** A pane on a host shows its host in its tab and its strip. A new tab or a split beside it opens on the same host. It comes back when Deck starts again, by connecting again; what ran in it ended with the connection.
- **Sessions.** New session offers each host. There Deck starts Claude Code, which takes the session ID Deck chooses; Codex and Antigravity choose theirs themselves, and Deck cannot read it on a host yet. Deck keeps the session's host, folder and title itself, so it sits in its domains like any other, opens again with `claude --resume` on its host, and takes the title Claude Code gives it there until you name it in Deck. It leaves Deck when it leaves its last domain; the host keeps it.
- **Not on a host.** The side panel shows this machine's files, so a pane on a host has no Files or Changes, and its paths are not links. Search, usage and what a session wrote read this machine's records only. A program on a host stops when its connection drops: nothing there keeps it.

## Monitor

The third view shows what the machine is doing, as an activity monitor does, and what Deck's own panes cost. With hosts, a menu at its top chooses this Mac or a host, whose readings come over SSH: the same cards and processes, without the panes. A Linux host tells of each processor and of NVIDIA graphics; a Mac reached over SSH tells how busy its processors are together.

- **Cards.** Processors, with a bar for each one and the load; memory in use, with swap; the graphics processor; bytes received and sent; bytes read and written, with how full each volume is. Each draws the last two minutes, and a point under the pointer says what it was.
- **Motion.** A reading is taken every two seconds, and each line glides one reading behind, so it moves steadily. With reduced motion asked for, a chart is drawn once a reading and stands still between.
- **Panes.** Each open pane with what its processes add up to: the agent or shell it runs, and everything started under it. A row opens its pane.
- **Processes.** The processes of every user, the first twelve or sixty by any column, with a filter by name, owner, number or pane that reaches the rest. One started in a pane is marked with that pane.
- **Idle cost.** The machine is read only while the view shows in a window in sight.

Memory in use is what programs hold, what the system keeps for itself and what it has compressed, as Activity Monitor counts it; files kept at hand do not count. A process's memory is its whole footprint, compressed and swapped parts included. macOS tells that only for your own processes, so another user's shows the part in memory now, in lighter ink. A process's share is of one processor, so a busy program can pass 100%. Deck ends no process: closing a pane ends what runs in it.

## Settings

Settings open with ⌘, or from the foot of the list, which shows your name and picture as Claude's desktop app does. A change shows at once, and the store keeps it.

| Page | Content |
| --- | --- |
| Profile | Your name and picture, lifetime figures and a year of token activity, as Codex's profile shows them |
| Appearance | Theme, colour mode (light, dark or follow the system) and interface font |
| Terminal | Font, size and line height, with a preview |
| Shortcuts | Every keyboard shortcut. Click a key, then press the new one. A key in use is refused, and Reset puts one back. |
| Hosts | Every host, with where it is, whether it comes from your `ssh` config and whether a password is kept. Each row connects, tests, edits and deletes or hides, and its menu holds the rest. The page explains nothing at length: a label and a placeholder say what a field takes |
| Usage | Overview: each agent's plan limits. Analytics: the tokens the agents used on this machine |
| About | Version, source and licence |

**Profile.** There are no accounts. The name and picture stay in the store on this machine. The figures cover every day the agents' records hold: lifetime tokens, the peak day, days active, and the longest and current streaks of days in use.

**Usage** is in two tabs, as in Codex's app.

- **Overview.** A card per agent with a bar for each window of its plan, how much is used and when it starts again, as the agent itself reports it. Deck never reads an agent's login. Codex records its limits with every reply. Claude Code and Antigravity are asked through their own `/usage` command, which uses no model, when Deck starts and when the page opens, at most every two minutes. A card shows the last answer until the new one comes.
- **Analytics.** The last 7, 30 or 90 days, or a year a week to a bar, for every agent or one: tokens, replies, the share of input read from the prompt cache, and output; tokens by day stacked by agent, with each agent's share; then the sessions or the models that used the most. A session the agent lists opens on a click.

Each reply counts once. Claude Code writes a reply in parts and copies earlier replies into a resumed session, so a reply counts by its message ID. A forked Codex session begins with a copy of the events before the fork, so an event counts by its time and running total. Deck estimates no cost: prices change, and a plan is not billed by the token.

## Themes

**Noema**, the default theme, takes its colours from the Noema Kit mark and draws the map as an ink graph: a dot per domain, deeper for recent work, an open ring when empty. **Galaxy** draws domains as stars on a night sky; [its README](../ui/themes/galaxy/README.md) describes it. [Themes](themes.md) says how to make one.

## Later

- More agents, such as OpenCode
- Themes loaded from outside the app
- A prompt per domain, inherited by its subdomains
- Skills, system load and memory per domain
- Links between sessions: fork, reference and handoff
- On hosts: Codex and Antigravity sessions, files and changes, and programs that outlive a dropped connection
