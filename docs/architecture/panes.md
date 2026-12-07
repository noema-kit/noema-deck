# Panes

A pane runs one command on a pseudoterminal: an agent on a session, or the user's login shell. A keeper holds the pseudoterminal, so the command can outlive Deck. [Terminal](terminal.md) tells how the terminal in a pane behaves, [Chat](chat.md#a-tabs-face) how a session's chat shares its pane, and [Design › Terminal](../design/terminal.md) what a person sees.

## Tabs and faces

- **Tabs.** The page keeps the open panes as a tree: a group of tabs, or a split of parts in a row or a column, each with its share of the room. Every open pane is a tab of one group, and only the one in front is shown. The tree is kept in the store with each group's tabs and the one in front, so the next run tiles them as they were; a pane alone, as Deck kept it before it had tabs, is read as a group of one. The page builds its groups again only when the splits change. A tab that joins, leaves or moves leaves the groups' boxes in place, and only a pane that comes from another group moves, as WebKit styles a moved one again from scratch. Bringing another tab forward only shows and hides.
- **Faces.** What fills a pane's body is its face, today a terminal. The page asks a face to focus, fit, clear, find, take dropped files, take on a look and close, and only the terminal's own code reaches xterm.js, so a body of another kind can answer the same calls.

## Keepers

A keeper is Deck's own program started again with `--keep`, in a process group of its own, so a Control-C where Deck was started stops Deck alone. It runs the command and listens on a socket in `keep/` beside the store, a folder only the user can open, since whoever reaches a keeper can type into what it runs.

Deck connects at once and stays connected, and the keeper takes the connection on a thread of its own as it comes, so a new pane waits for no tick of its watch; frames carry what is typed, the terminal's size, the word to stop and whether to run on in the background one way, and what the program prints the other. Typing waits in a queue in the keeper, so a program that stops reading holds up neither a new size nor a stop. A program that ends at once may take its keeper with it before Deck has joined: macOS then refuses to set anything on the socket, which is no failure, as what the keeper sent is still there to read.

### On pipes

An agent run as a chat speaks lines of JSON and wants no terminal, so its keeper runs it on pipes and passes whole lines on, what the agent says of trouble among them. It runs in a process group of its own, which is stopped whole, so what it started in the background stops with it.

With Deck away, that keeper:

- lets the agent end once its turn has, which Claude Code's `result` line, Codex's `turn/completed` and the answer to an ACP `session/prompt`, which names its stop reason, tell;
- keeps one that asks, which a `control_request` or a request of Codex's or of an ACP agent tells;
- and takes one told something since, or answered, as at work, line by line, however the lines are split into frames.

Typed and printed streams go in frames of a megabyte at most, so a line holding pictures crosses whole. A test quits Deck mid-turn under both shapes of turn and sees the agent run to its turn's end, then stop, and another reads Claude Code's own last line of a turn.

### Deck away

When Deck quits or crashes, its connections close and the keeper reads on, so the program never waits on a full terminal. It stops the program once that is done: an agent when its last report says idle, done or failed, or when it reports nothing and has printed nothing for a minute, or says it works and has printed nothing for ten; a shell when it has the terminal back, at its prompt. One blocked on the person waits on, and one put in the background, by a frame of its own, runs until it ends or its pane is closed. Until Deck first connects, the keeper waits up to thirty seconds before counting it away.

### Found again

Each pane is kept for the next run with its keeper's name. At the next start Deck connects to each keeper still there and the page draws what it kept: the first 64 KB the program printed, which set the terminal up, and the last 4 MB. A chat's are cut at line ends, so its driver reads only whole lines, and takes its agent as greeted and its session as open, as their first answers may be gone. The answers xterm.js gives to the questions in it are dropped, as the program had them long ago and would take them for typing. A keeper that has gone leaves the pane to start again on its session, as before keepers.

A shell in the background is kept with no place in the layout, and is only found again: once its keeper has gone it is dropped, and no new shell starts.

### One Deck at a time

A keeper answers one Deck. While one holds it, as when a second Deck runs on the same store, a newcomer is answered `busy` and let go, and opens nothing in its place; its tab shows the record until Run again or Retry finds the keeper free. A newcomer asks again for a second first, for a Deck that has just quit, and a Deck whose window loads again lets go of its own hold. Meanwhile each pane already names the keeper it asks for, so what the newcomer keeps for the next run, in the store both share, still names it, and no keeper the other Deck holds is taken for a stray.

### Strays

Once the kept panes are found again, Deck reads the running processes' command lines for keepers of shells in `keep/` that no pane names, and finds each again as a shell in the background, so none runs out of reach. One started in the last five seconds is left out, as Deck may still be joining it. Agents and chats are left alone: their keepers stop them once done.

### Ending

A pane ends when its keeper does: when the terminal closes, or a second after the process exits if something it started holds the terminal open. Closing a pane stops its program.

## Agents typed in a shell

A shell on this Mac is looked at a moment after a line, a Control-C or a Control-D is typed in it, and every two seconds while it runs an agent.

- **Knowing the agent.** `typed` asks the system which process group is in front on the shell's terminal, `e_tpgid`, and reads the words its leader was started with, through sysinfo. `agent::typed` knows an agent's interface by its program's name, also after `node` or a shell that runs it as a script, and leaves out subcommands, a first word that is not an option, and runs without a terminal, such as `-p`.
- **Finding the session.** It is the one the agent notes it has open, which its own picker or `/resume` changes: Claude Code in `sessions/<pid>.json` beside its transcripts, Codex in the latest rows of `logs_2.sqlite` under `pid:<pid>`, and `agy` in the log it holds open, `log/cli-<time>.log`. Else it is the one the words name, with `--resume`, `--session-id`, `resume <id>` or `--conversation`; and where neither says, the first new session of that agent in the folder the shell works in, or one there that changed since. Until the agents list it, their sessions are read again every three seconds.
- **Drawing.** The tab is drawn as an agent's, in the theme's tone. An agent started as typed keeps the theme its settings choose, so where that is of the other mode, as `agy`'s `colorblind-friendly dark` on a light page, its colours are turned over, as for a pane whose mode changed.
- **Handing over.** For the chat, `stop_typed` sends the group in front `SIGTERM` and the page waits until the shell has its terminal back; the shell's pane is then kept beneath the chat's. Going back, the shell is the pane's again: ⌃C leaves it so, and the terminal switch has the core type the agent's own command for the session there, `retype`, going to the session's folder first.
- **Kept.** Such a tab is kept as a shell while its shell runs the agent, and as a session marked `shell` while its chat does. A shell's keeper stops it at its prompt once Deck is away, so a tab found again with no shell beneath opens a new one in the session's folder.

## Reading and writing

- **Many panes.** Any number can run. The interface keeps reading those out of sight too, which is how it knows a session is active.
- **Reading waits.** The interface asks for output and the answer comes when there is some, or after twenty seconds.
- **Writing.** Each pane has a lock of its own for writes to its keeper, so a program that stops reading holds up only its own pane.

## Environment

A desktop app starts without a terminal's `PATH`. Deck asks the login shell for its environment at startup, and again later if it did not answer in time, and runs every agent with it. A shell pane is a login shell, which makes that environment itself, so it starts from Deck's own, as in a terminal app: given what the profile already made, it would list every `PATH` folder twice, in another order.

Every pane goes without the variables of whatever terminal started Deck, and has `TERM=xterm-256color`, `COLORTERM=truecolor` and `TERM_PROGRAM=NoemaDeck`. A program missing from that `PATH` is named as such, rather than with every folder searched.
