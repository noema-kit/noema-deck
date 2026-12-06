# Window

The session list runs down the left, and the map, the terminal or the monitor fills the rest. [Architecture › Interface](../architecture/interface.md) says how the page is drawn.

## Layout

As in Claude's and Codex's desktop apps there is no top bar: the window's buttons and the list toggle sit at the top left, and one switch for the three views follows them. In full screen, which hides the window's buttons, the toggle moves to the window's edge. It fills the top of the list, names the views when the list is wide enough, and keeps to its icons beside the toggle when the list is hidden. The empty parts of the headers drag the window.

| Part | Content |
| --- | --- |
| Session list | New session, new shell and search; the open panes; the hosts; then every domain as a folder holding its subdomains and its sessions, newest first, each marked with its agent. Each of these three parts folds away at a click on its heading, moves when its heading is dragged above or below another, and is taken out of the list or brought back from its menu, which the heading's button and a right click open. The list keeps the order, and says how many parts are out. Your name and picture, and Settings, sit at the foot. |
| Map | Domains and links, with pan and zoom. Size follows the session count, colour follows recency over three months. |
| Domain panel | The selected domain's name, parents, subdomains and sessions. |
| Terminal | Groups of tabs, tiled in rows and columns. Every tab keeps running, in front or not. |
| Side panel | Beside the terminal: every change of the repository the active pane works in, and its files, open in tabs to read, edit or preview. |
| Monitor | The machine's processors, memory, graphics, network and disks, the open panes and the processes, or a host's. |

The [Terminal](terminal.md), [Side panel](side-panel.md) and [Monitor](monitor.md) pages tell more of each.

- **Domain tree.** A domain is a folder, empty while it has no session. A session carries its agent's logo, Claude's, OpenAI's or Antigravity's, and its time; a running one shows its [state](sessions.md#state) in the logo's corner. A shell carries a terminal window. A domain with two parents appears under both. A search unfolds everything and keeps what matches, by name or by [what was said](sessions.md#finding-and-naming). Folding is remembered.
- **Sizes.** The list, the panel and the dividers between panes drag by their edges and are remembered.
- **Tooltips.** Resting the pointer on a control shows what it does and its shortcut.
- **Motion.** A view fades in, the panel slides in, a popup settles, and the rows a domain unfolds slide out from under it. Each takes under a fifth of a second, and none moves when the system asks for less motion.

## Keys

- **Shortcuts.** As in Claude's and Codex's desktop apps, ⌘N starts a session, ⌘W closes the tab, ⌥⌘W runs a shell in the background and ⇧⌘T opens a closed tab again, ⇧⌘] and ⇧⌘[, or ⌃⇥ and ⌃⇧⇥, bring forward the next and previous tab, ⌘1 to ⌘8 a group's tab by its place and ⌘9 its last, ⌃⌘1 to ⌃⌘3 the map, terminal and monitor, ⌥⌘A the next session that needs you, ⌘H shows or hides the session list and ⌘F searches it. ⌘/ lists every shortcut. Hide stays in the app menu without ⌘H.
- **Command center.** As in VS Code, ⇧⌘P runs any shortcut's command by its name, those run from it lately first, the last first and marked recently used, and ⌘P goes to an open tab by its name, the first not in front chosen; a `>` typed first asks for commands. A command that opens something from the list, as New session, opens it in the middle of the window while the list is hidden.
- **Zoom.** ⌘= and ⌘− draw the whole window larger or smaller, from 67% to 200%, and ⌘0 puts it back, as in Claude's desktop app. The zoom is remembered. In a browser, the browser zooms its own page.

Settings › Shortcuts moves any of them, as [Settings](settings.md) tells.

## Map

- **Editing.** Add, rename, move, link, unlink and delete domains. Shift-drag links a parent to a subdomain. A folder path given as a name imports the folder and two levels inside it.
- **Arrange.** Root domains gather at the centre, and each level of subdomains lies on a wider ring, so distance shows depth. Each root keeps its own slice, and linked domains are drawn together. One step undoes it.
- **Assigning.** A session dropped on a domain, on the map or in the list, joins it.

The theme decides how the map is drawn, as [Settings › Themes](settings.md#themes) tells.
