# Design

Deck sorts Claude Code, Codex and Antigravity sessions by domain, runs them as chats or in tabbed terminal panes beside the files they work on, on this machine or on a host over SSH, and shows what either is doing meanwhile. [Architecture](architecture.md) says how it is built.

## Principles

- **Agents own their sessions.** Deck keeps no copy of a session: its terminal is the agent's own interface, and its chat draws the agent's own record. Deck stores only where each session belongs.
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

The session list runs down the left, and the map, the terminal or the monitor fills the rest. As in Claude's and Codex's desktop apps there is no top bar: the window's buttons and the list toggle sit at the top left, and one switch for the three views follows them. In full screen, which hides the window's buttons, the toggle moves to the window's edge. It fills the top of the list, names the views when the list is wide enough, and keeps to its icons beside the toggle when the list is hidden. The empty parts of the headers drag the window.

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
- **Keys.** As in Claude's and Codex's desktop apps, ⌘N starts a session, ⌘W closes the tab and ⇧⌘T opens it again, ⇧⌘] and ⇧⌘[, or ⌃⇥ and ⌃⇧⇥, bring forward the next and previous tab, ⌘1 to ⌘8 a group's tab by its place and ⌘9 its last, ⌃⌘1 to ⌃⌘3 the map, terminal and monitor, ⌥⌘A the next session that needs you, ⌘H shows or hides the session list and ⌘F searches it. ⌘/ lists every shortcut. Hide stays in the app menu without ⌘H.
- **Command center.** As in VS Code, ⇧⌘P runs any shortcut's command by its name, and ⌘P goes to an open tab by its name, the first not in front chosen; a `>` typed first asks for commands.
- **Zoom.** ⌘= and ⌘− draw the whole window larger or smaller, from 67% to 200%, and ⌘0 puts it back, as in Claude's desktop app. The zoom is remembered. In a browser, the browser zooms its own page.

## Map

- **Editing.** Add, rename, move, link, unlink and delete domains. Shift-drag links a parent to a subdomain. A folder path given as a name imports the folder and two levels inside it.
- **Arrange.** Root domains gather at the centre, and each level of subdomains lies on a wider ring, so distance shows depth. Each root keeps its own slice, and linked domains are drawn together. One step undoes it.
- **Assigning.** A session dropped on a domain, on the map or in the list, joins it.

## Sessions

- **New session.** Choose an agent, a domain, a folder and an optional name, and, when there are [hosts](#hosts), this Mac or one of them. Beside Start, choose whether it opens as a chat or in a terminal, as Settings says first; an agent named in Settings has only a chat. The session is assigned at once, and the agent is remembered for next time, unless Settings › General names one to offer first. Claude Code takes the name as `--name`. Codex and Antigravity choose the session's ID themselves, so Deck follows the first new session of that agent in that folder and names it once the agent has stored it. Each stores a session at its first prompt, so one closed before then is dropped, as is one still waiting when Deck quit. While one waits, another new session of that agent in that folder is refused, as Deck could not tell the two apart.
- **Mode.** Claude Code sessions Deck opens or starts run in Auto mode, which asks only for what looks risky; the mode chip, or ⇧⇥ in a terminal, changes it.
- **Add existing.** A picker over every agent's history, for one agent or all, from a domain's panel or from **New session**, for the domain chosen there.
- **Session menu.** Right-click a session, in the list, a domain's panel or on its tab: open it as a chat or a terminal, beside or below; fork it (Claude Code and Codex); rename it; copy its ID or resume command; show its folder in Finder; remove it from the domain, or stop and close it.
- **Search.** The list's search and the picker's find a session by its title, folder or agent as you type, and a moment later by what was said in it: what you typed and what the agent answered, in any letters' case. Such a session shows the first place the phrase was said beneath its title. What tools printed is not searched.
- **Titles.** The agent's own title or name, else the first prompt, else, for Claude Code, the first command, such as `/login`.
- **Renaming.** A double click on a row or a pane's title. Deck writes the name where the agent keeps it, as its own renaming does, so both agree.
- **State.** Claude Code and Antigravity say what they are doing, and Deck shows it: active while one works, waiting while it needs your permission, your answer or a sign-in, and ready once it finished out of sight. A waiting session takes the theme's warning colour, says what it waits for under the pointer, and puts a dot of that colour on the terminal button, where a ready one puts its own. Of a program that says nothing, such as Codex or a shell, Deck knows only the output: active while it writes, quiet after three seconds, and ready when it fell quiet with output nobody saw.
- **Reopening.** Open panes come back at the next start, tiled as they were. Run again restarts an ended pane in its place.
- **Quitting.** What a pane runs carries on while it has work: an agent mid-reply finishes it, one waiting for your answer waits for it, and a shell finishes its command. The pane comes back with what happened meanwhile. Agents and shells with nothing to do stop when Deck quits, and start again on their session.

## Terminal

- **Tabs.** A pane runs an agent on a session, or the login shell, and is a tab in a group. Each group has a strip: its tabs, a button for one more, then the tools of the tab in front, its chat and terminal switch and Run again. The window's own tools stand once, at the right of the strip at the top right, as in Claude's desktop app: Changes, Files and Web for the active pane, and the splits of its group. A right click on a tab opens its session's menu, and the list's row shows a session on the map. A tab carries its agent's logo with the session's [state](#sessions) in its corner, comes forward at a press, closes by its button or a middle click, and is renamed by a double click. A new session or shell opens as a tab beside the one in front, where that one works now. ⇧⌘] and ⇧⌘[, or ⌃⇥ and ⌃⇧⇥, go through a group's tabs, and ⌘1 to ⌘9 pick one. A tab is as wide as its name, up to a limit, and as wide in front as behind, so nothing shifts when another comes forward. A strip too narrow for everything keeps its tabs: the splits go first, then the other buttons, then the tabs behind give way, the longer names more, down to their logos, while the one in front keeps its name; then the row scrolls, with the one in front kept in sight and the button for one more beside it.
- **Groups** tile in rows and columns. ⌃⌘V and ⌃⌘H split the active one with a shell, side by side or one above the other, as Vim's vertical and horizontal splits. ⌥⌘ and an arrow move to the group that way, and ⌘] and ⌘[ to the next and previous.
- **As in a Mac terminal**, ⌘← and ⌘→ go to the line's ends, ⌥← and ⌥→ a word along, ⌘⌫ deletes the line, ⇧⏎ breaks a line in an agent's prompt, an agent that asks hears ⌥⏎ and ⌃⏎ as themselves too, ⌘K clears the pane, ⇧⌘F finds text in it and ⌥-drag selects even when a program has the mouse. ⌘-click opens a web address in the browser, and a file a pane names in the [side panel](#side-panel), at the line it gives, as `src/main.rs:12`; a folder shows there as a tree. ⌥⌘-click opens either in its own app instead. Files dropped on a pane come as their paths.
- **Carrying.** Drag a session from the list, or a tab, into the terminal. On a strip it goes between the tabs there; in the middle of a pane it joins that group's tabs; near a pane's edge it splits the group.
- **Closing.** A tab closes when its process exits, and its group with its last tab. One that fails within two seconds stays open, so its output can be read.
- **Resizing.** When a pane changes size, as the list shows or hides, its lines wrap again and an agent draws again; you stay on the line you were reading, and the pane shows the new drawing at once.
- **Colours.** Panes take the theme's sixteen-colour palette for the mode in view. A shell shows the colours you chose, a prompt's among them, exactly. On a light ground, an agent's own colours beyond those sixteen keep their hue at less strength, and its pale plates sit as faint as the chat's code, so its blues and greens come to the theme's quiet tone; its text too faint to read is darkened, as VS Code does. On a dark ground, agents' colours show exactly too. Programs that ask, such as Neovim, are told when Deck turns light or dark. Claude Code and Antigravity start with the light or dark theme that matches and keep it. After a change they go on working, and Deck turns their colours over: each keeps its hue and takes the lightness opposite its own, in what they have drawn and in what they draw next, and gets its own back when the mode returns. A ground turns more gently than text, so the plate behind code stays as faint on a light page as on a dark one, as the chat draws code. Noema's light palette keeps every hue readable on its page as it is, with pale greys for what programs set behind text. Their pane keeps a button that reopens the session in the agent's own colours for the mode.
- **Environment.** A pane gets the login shell's environment, a UTF-8 locale if the profile sets none, and `TERM_PROGRAM=NoemaDeck`. It drops the variables of the terminal Deck was started from, which would make programs speak that terminal's dialect.
- **Fonts.** Deck bundles no typeface. A prompt that draws icons needs a font that has them, such as a Nerd Font; the font menu marks these.

## Side panel

Agents write files; the side panel shows them without leaving Deck, as Claude's and Codex's desktop apps do. It sits to the right of the terminal and follows the active pane: for an agent's pane the session's own folder, for a shell the folder it is in now. **Changes**, **Files** and **Web** stand once at the top right of the terminal, and ⇧⌘G, ⇧⌘E and ⌥⌘B show the first two, or the panel as it was. With both open, Changes sits above Files; the line between them and the panel's edge drag, and any section can fill the window in place of the terminal.

- **Changes** lists every changed file at once, each against a base, with the lines it added and removed: removed lines above added ones, unchanged stretches folded. The picker at the top names the repository and what is compared, as `noema-deck main → working tree`, and offers the repositories and worktrees to compare in, those the session's agent wrote in among them, and the base: uncommitted changes, unstaged, staged, or everything on the branch since it left the default one. In an agent's pane, **This session** keeps to the files that agent wrote, as its own records tell; a shell command's writes leave no such record. **Revert** on a change puts it back at once and offers Undo. A file's button, or a double click on a line, opens it in Files.
- **Files** shows the folder as a tree, faint where the repository ignores it and coloured by change, with a dot on each folder that holds one, and the files open in tabs. Its filter (⌥⌘P) finds any file by the letters of its name; after `?` it finds text in the files, and opens a match at its line. A narrow panel shows the tree or the file, and the tree button switches.
- **A file** is highlighted by kind in the terminal palette's colours, and ⌘S saves it. A changed file also shows its changes since the last commit. Pictures show as pictures; a file too large or not text opens in its own app. A right click on a file, in the tree or among the changes, opens it, opens it in its own app, shows it in the Finder, or copies its path.
- **Markdown** shows as it reads, as GitHub and Obsidian show it: front matter as properties; tables with their alignment, task lists, footnotes and plain HTML; Obsidian's `[[links]]` to notes, found by name in the folder, embedded pictures, callouts that may fold, `==highlights==`, `#tags`, and `%%comments%%` left out; TeX math between dollars; Mermaid diagrams in the theme's colours; and code in its language's colours with a Copy button. Source edits it, and the outline jumps to a heading.
- **Changed elsewhere.** The panel looks again every few seconds while it shows. An open file an agent rewrote comes in by itself, keeping your place; one you have typed in keeps your text and offers **Reload** or **Save mine**. A save is refused if the file changed since it was read, so nothing is written over unseen. Unsaved text stays when a tab closes, marked in the tree, and comes back when it opens again.
- **Web** shows the pages the active pane serves: the ports that its program, and what it started, listen on, a page of the first in a frame, and the others to choose. The frame shows once its page has come, on the panel's own ground; a page that sets no colours of its own still draws itself light, as in any browser. An address on this Mac typed at the top shows there too, and one elsewhere opens in the browser, as does the page shown, with its button. A web address on this Mac clicked in a chat opens here. Web shows on its own, Changes and Files in its place.
- **Keys.** In the panel ⌘F and ⇧⌘F find in the file, or else in Files puts the keys in the filter, and ⌘W closes the file in front, or else the section, giving the keys back to the pane. Tab reaches the tree and the lists, the arrows move between their rows, and Return opens one. Every other shortcut works as anywhere else.

**Opened from elsewhere.** Deck is where files open:

- `noema-deck open src/main.rs:12` shows a file in the window at a line, or a folder as a tree, starting Deck if need be. Given a session's ID it opens the session in its agent, as before.
- The Finder lists Deck under Open With for every text file, and Get Info can make it the default for a kind.
- A `noema-deck://open?path=…&line=…` address does the same from a page or another app. It can only show a file, never run or change one.
- What another app opens shows without its repository's changes until **Compare with Git** is pressed, since a repository can name commands for Git to run.

## Chat

A session also shows as a chat: what you and the agent said, drawn from the agent's own record, and typed into without a terminal. Deck stores nothing of it, so any session reads so, whether it runs here, elsewhere or not at all. Claude Code, Codex and Antigravity read so on this Mac, and Claude Code on a [host](#hosts). An agent named in Settings › Agents, such as OpenCode, that speaks the Agent Client Protocol runs only as a chat; Deck cannot read its record, so it tells the session again each time it starts, which opening its chat does.

- **Two faces.** A session's tab has a switch between its chat and its terminal, and ⇧⌘J turns between them. **Read as a chat**, on a session's row in the list, opens it as a chat. A tab comes back at the next start as it was left, with what you had typed and not sent.
- **Which face.** Settings › General says whether sessions open as a terminal or as a chat, and New session asks each time.
- **Its agent.** A chat starts its agent, with no terminal, as it shows, unless the session's terminal runs it, so what it runs with, its commands and its context are there before anything is said. Settings › General can leave it until you type, which also starts it again once it has ended. An agent that cannot open the session says why, and what you send it then fails at once with the same words.
- **Typing.** ⏎ sends and ⇧⏎ breaks the line; ↑ in an empty box brings back what you sent last, and ⇧⇥ turns to the agent's next mode, as in Claude Code. What you sent shows at once, faint until the agent has taken it. While the agent works, ⏎ holds what you typed until its turn ends, over the composer with ways to send it now, change it or drop it, and ⌘⏎ sends at once. The button stops the turn, and so does ⎋, which gives back what was held.
- **The composer.** A `/` at the start lists the agent's own commands and skills, and an `@` finds a file by its name, as Files' filter does: ↑ and ↓ choose, and Tab or ⏎ finishes. Pictures are attached by pasting, by dropping or with `+`, and go with what you type; another file dropped is mentioned by its path. As in Claude's desktop app, the box is one line: `+`, what you type and the button, which stay at its foot as the text grows. Under it, quiet and to the right, one chip names the model with its effort, "Opus 5.5 High": its menu offers the models, the rest under More models, and Effort and any other setting as rows that open their choices beside it. The mode has its own chip, then a usage ring that fills as the context does, once the agent tells it; its menu shows the plan's limits for Claude Code, Codex and Antigravity, when each resets and how much is used, with See all for Settings › Usage. They show a change once the agent has made it; Codex takes one with its next turn, so it shows at once. Before the agent runs, they name what it last started with, and one chosen then is what it starts with; the `/` list is there at once too.
- **Asks.** What the agent waits for stands on the composer, where its answer is given: leave to use a tool, or for Codex to run a command, which the ask names, or to edit a file, which shows the change, with Allow, what the agent proposes to allow from now on, and Deny, which takes what you typed as what to do instead; its questions, each with its choices, or your own answer typed; and a plan to approve. The tab and the list mark a session that waits, as for a terminal.
- **One program to a tab.** A tab runs the agent's own interface in its terminal, or the agent with no terminal for its chat, never both. While the session runs in its terminal, the chat reads it, and a bar in the composer's place says so, with **Show terminal** and **Continue here**, which ends the terminal's program so the chat can run the session; turning to the terminal ends the chat's agent likewise. Neither ends an agent at work. The face turns at once; the program changes after. A new session its agent has not stored yet, as none is before its first message, starts again in the other face.
- **Type.** A column of about 55 rem in the interface's face at 14 px on 1.5 lines, as Claude's desktop app sets it with a little more room for Chinese, or at the size and width Appearance gives: narrow, medium or wide, as Claude's desktop app offers. Chinese takes the system's Chinese face, spaced from Latin words and broken by Chinese rules. What you typed keeps its tabs four wide, sets a command of the agent's own or a skill in its own type, and code between backticks or ``` fences as code. Answers set headings smaller than a document's, lists close together, code on quiet plates coloured as the terminal colours it, and tables between hairlines.
- **Look.** What you typed sits on its own side, on a plate. The transcript fades under the composer, the one raised thing, whose button is a quiet disc that fills with the accent once there is something to send. In light, plates take the theme's raised colour and the composer is lighter than the page; in the dark, both mix the theme's ink into its ground with hairline edges, and in Galaxy the composer and what stands on it are glass over the sky. Word of what happened stands between hairlines, a failure in the agent's words on a tint. Work under way breathes, the one thing that moves by itself, and a reply still being written waits to colour its code and draw its diagrams until its turn ends. Code has Copy, and a shell block Run, once the pointer rests there; a turn's last line has **Copy** for its answer, and what was said, steps' output and documents can be selected. A new chat names its agent and folder in the middle, with how to begin. Scrolled away from the end, a round button goes back to it, marked once something new has come.
- **Rows.** What you typed, under its pictures, with **Copy**, and the acts below, under it while the pointer rests there. What the agent answered, as Markdown, and what a command of its own printed, where a `$` is a shell's, never maths. A compaction is one line, **Earlier turns were summarised**, that unfolds the summary it left, which is not shown as something you said. Between two answers, the agent's work folded to one line that says what it did, in the order it did it, as `Thought 6s · read 3 files · ran 2 commands · edited style.css`, with the lines an edit added and took away, how many steps failed, and, as in Claude's desktop app, small at its end the pictures its steps answered with, such as a screenshot, each larger under its step and whole on a click. The agent's task list is a card where it last told it, as in Claude's desktop app: a check for what is done, a turning ring for the task in hand, a dashed ring for what is to come. While a turn runs, its last line says what the agent does, as `Running git log…` or `Thinking`, beside a stirring mark and the time the turn has taken. A page on this Mac a step names, as a dev server's `localhost` address, is a card under its work that opens it in Web. A turn ends with its length and the files it changed. Under an answer, **Fork from here** opens a new chat that holds the conversation through it, as Claude's desktop app does. Copy turns to a check for a moment, as in Claude's desktop app, and other messages come as a quiet card at the window's foot.
- **Work unfolds twice.** To its steps, each with what it did and how long it took, and a step to the command and what it printed, as one console, or to an edit's lines. What is unfolded stays so while the chat is read again.
- **Links.** A file's name opens the file in the side panel, and the counts of an edit or of a turn show Changes. A shell block in a reply has **Run**, which types its commands into a shell that waits at its prompt in the session's folder, opening one below the chat if none does.
- **On the composer.** A ring under it fills as the conversation takes the agent's context, and opens the plan's limits. Above the composer stand the work the agent runs in the background, each with **Stop**; and word that your plan reached a limit.
- **Your messages.** For Claude Code and Codex on this Mac, each has **Fork from here**, which opens a new chat that holds the conversation before that message, with the message typed in it, running with the model and effort the session ran with; and, for Claude Code, **Put back files changed since**, which asks first, then puts back what the agent changed after that message and names the files. Claude Code keeps files as they were only for sessions it ran in its own interface or as Deck's chat.
- **Sub-agents.** A step that handed work to a sub-agent unfolds to that sub-agent's steps, as it tells them while it runs or as its own record keeps them.
- **Notes from Changes.** A click on a line's number in Changes takes a note on that line. The notes gather above the changes and go to the session's chat as one message, each with its file, line and the line itself. They stay with their repository, and show and go only while Changes shows it.
- **Notifications.** When an agent that says what it does waits for you or finishes while Deck is in the background, macOS is told, under the tab's name, for chats and terminals alike. Settings › General turns this off.
- **Following.** A chat that runs the agent shows what it writes as it writes it. One that only reads looks at the record again every second and a half while in sight, so a session at work elsewhere shows as it goes. A chat opens at its end. What you send moves to the top of the view, with room beneath it for the reply, as in Claude's desktop app, and nothing the agent writes then moves the view: the reply grows into that room and on below, you scroll as you read, and the round button goes to the end, which the view then keeps until you scroll away. A reply comes out smoothly, a little at a time however it arrives, and each of its blocks is drawn once it has ended, so what you read above the block still growing stays still. Scrolling to the top brings the turns before, as do turns too short to fill the view.
- **Agents named in Settings.** Each has a name and the command that runs it, as `opencode acp`. New session offers it by its name. Deck keeps its sessions as it keeps those on hosts, under the title the agent gives, or else the first words you sent, until you name it. A turn the agent ends having said nothing gets a note that says so, as some agents drop their own errors.
- **Quitting mid-turn.** An agent at work in a chat finishes its turn with Deck closed, and one that asks waits; the chat shows what came meanwhile when it opens again, without asking again what you had answered. What you held for the turn's end is given back to the composer, not sent.
- **Not yet.** A mark for what came while you read elsewhere, and rewinding the conversation itself, where a fork serves.

## Hosts

A host is a machine reached over SSH. Deck runs your own `ssh` for all of it, so your keys, your agent, jump hosts and every option in `~/.ssh/config` apply. Deck keeps no key, and a password only when you give it one. Nothing is installed on a host.

- **Which hosts.** Every host your `ssh` config names, without the patterns that stand for many, and those you add in Settings with a name, an address as `user@machine`, a port and a folder. A host added in Deck is deleted there, and Undo takes that back. One the config names is changed in the config: Deck keeps a folder and a password for it, and hides it from its lists when you ask, until you show it again.
- **In the list.** Each host has a row: a click opens a shell there in a new tab, in its folder, and its mark shows while a connection is open. Its tools show the Monitor for it and a menu, which a right click opens too: a shell, a session, the Monitor, a test, editing, a copy to change, the `ssh` command to copy, disconnecting, and deleting or hiding.
- **Connect in a few keys.** ⇧⌘K opens a palette of the hosts, filtered as you type. An address typed there, as `user@machine`, can be reached without keeping it.
- **One connection.** The first `ssh` to a host opens a connection that the next ones share, and that stays ten minutes after its last use. So a second shell, a reading for the Monitor or a title read in the background starts at once and asks for no password again. A host that wants a new key accepted, or a password Deck does not keep, is first reached in a terminal, where `ssh` can ask.
- **Passwords.** A host's password, given in its form, is kept in the macOS Keychain and nowhere else. Deck gives it to `ssh` when a connection opens, in a pane or in the background, so nothing asks for it. One the host refuses is said so and not offered again until you change it. The form shows that one is kept, never which, and forgets it.
- **Shells.** A pane on a host shows its host in its tab. A new tab or a split beside it opens on the same host. It comes back when Deck starts again, by connecting again; what ran in it ended with the connection.
- **Sessions.** New session offers each host. There Deck starts Claude Code, which takes the session ID Deck chooses; Codex and Antigravity choose theirs themselves, and Deck cannot read it on a host yet. Deck keeps the session's host, folder and title itself, so it sits in its domains like any other, opens again with `claude --resume` on its host, and takes the title Claude Code gives it there until you name it in Deck. It leaves Deck when it leaves its last domain; the host keeps it.
- **Chats.** A Claude Code session on a host runs there as a chat too, over the same connection, and reads as one from its record there, a stretch at a time. Its shell blocks run in a shell on the host. Its `@` lists no files, and its paths and counts are not links, as this Mac's files are not the host's. Pictures, sub-agents' own records and forks stay on this Mac's sessions.
- **Not on a host.** The side panel shows this machine's files, so a pane on a host has no Files, Changes or Web, and its paths are not links. Search, usage and what a session wrote read this machine's records only. A program on a host stops when its connection drops: nothing there keeps it.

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
| General | Whether sessions open as a terminal or as a chat, whether a chat starts its agent as it opens or once you type, the agent New session offers first, and whether Deck notifies. Settings open here |
| Profile | Your name and picture, lifetime figures and a year of token activity, as Codex's profile shows them |
| Appearance | Theme, colour mode (light, dark or follow the system), interface font, and the size and width of a chat's text |
| Terminal | Font, size and line height, with a preview |
| Agents | The agents that speak ACP, each a name and the command that runs it, added, edited and deleted here |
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

- Themes loaded from outside the app
- A prompt per domain, inherited by its subdomains
- Skills, system load and memory per domain
- Links between sessions: fork, reference and handoff
- On hosts: Codex and Antigravity sessions, files and changes, and programs that outlive a dropped connection
- Holding what was typed for a chat's next turn while Deck is closed
