# Panes

A pane runs one command on a pseudoterminal: an agent on a session, or the user's login shell. A keeper holds the pseudoterminal, so the command can outlive Deck. [Terminal](terminal.md) tells how the terminal in a pane behaves, [Chat](chat.md#a-tabs-face) how a session's chat shares its pane, and [Design › Terminal](../design/terminal.md) what a person sees.

## Tabs and faces

- **Tabs.** The page keeps the open panes as a tree: a group of tabs, or a split of parts in a row or a column, each with its share of the room. Every open pane is a tab of one group, and only the one in front is shown. The tree is kept in the store with each group's tabs and the one in front, so the next run tiles them as they were; a pane alone, as Deck kept it before it had tabs, is read as a group of one. The page builds its groups again only when the splits change. A tab that joins, leaves or moves leaves the groups' boxes in place, and only a pane that comes from another group moves, as WebKit styles a moved one again from scratch. Bringing another tab forward only shows and hides.
- **Faces.** What fills a pane's body is its face, today a terminal. The page asks a face to focus, fit, clear, find, take dropped files, take on a look and close, and only the terminal's own code reaches xterm.js, so a body of another kind can answer the same calls.

## Keepers

A keeper is Deck's own program started again with `--keep`, in a process group of its own, so a Control-C where Deck was started stops Deck alone. It runs the command and listens on a socket in `keep/` beside the store, a folder only the user can open, since whoever reaches a keeper can type into what it runs.

Deck connects at once and stays connected; frames carry what is typed, the terminal's size and the word to stop one way, and what the program prints the other. Typing waits in a queue in the keeper, so a program that stops reading holds up neither a new size nor a stop. A program that ends at once may take its keeper with it before Deck has joined: macOS then refuses to set anything on the socket, which is no failure, as what the keeper sent is still there to read.

### On pipes

An agent run as a chat speaks lines of JSON and wants no terminal, so its keeper runs it on pipes and passes whole lines on, what the agent says of trouble among them. It runs in a process group of its own, which is stopped whole, so what it started in the background stops with it.

With Deck away, that keeper:

- lets the agent end once its turn has, which Claude Code's `result` line, Codex's `turn/completed` and the answer to an ACP `session/prompt`, which names its stop reason, tell;
- keeps one that asks, which a `control_request` or a request of Codex's or of an ACP agent tells;
- and takes one told something since, or answered, as at work, line by line, however the lines are split into frames.

Typed and printed streams go in frames of a megabyte at most, so a line holding pictures crosses whole. A test quits Deck mid-turn under both shapes of turn and sees the agent run to its turn's end, then stop, and another reads Claude Code's own last line of a turn.

### Deck away

When Deck quits or crashes, its connections close and the keeper reads on, so the program never waits on a full terminal. It stops the program once that is done: an agent when its last report says idle, done or failed, or when it reports nothing and has printed nothing for a minute, or says it works and has printed nothing for ten; a shell when it has the terminal back, at its prompt. One blocked on the person waits on. Until Deck first connects, the keeper waits up to thirty seconds before counting it away.

### Found again

Each pane is kept for the next run with its keeper's name. At the next start Deck connects to each keeper still there and the page draws what it kept: the first 64 KB the program printed, which set the terminal up, and the last 4 MB. A chat's are cut at line ends, so its driver reads only whole lines, and takes its agent as greeted and its session as open, as their first answers may be gone. The answers xterm.js gives to the questions in it are dropped, as the program had them long ago and would take them for typing. A keeper that has gone leaves the pane to start again on its session, as before keepers.

### Ending

A pane ends when its keeper does: when the terminal closes, or a second after the process exits if something it started holds the terminal open. Closing a pane stops its program.

## Reading and writing

- **Many panes.** Any number can run. The interface keeps reading those out of sight too, which is how it knows a session is active.
- **Reading waits.** The interface asks for output and the answer comes when there is some, or after twenty seconds.
- **Writing.** Each pane has a lock of its own for writes to its keeper, so a program that stops reading holds up only its own pane.

## Environment

A desktop app starts without a terminal's `PATH`. Deck asks the login shell for its environment at startup, and again later if it did not answer in time, and runs every agent with it. A shell pane is a login shell, which makes that environment itself, so it starts from Deck's own, as in a terminal app: given what the profile already made, it would list every `PATH` folder twice, in another order.

Every pane goes without the variables of whatever terminal started Deck, and has `TERM=xterm-256color`, `COLORTERM=truecolor` and `TERM_PROGRAM=NoemaDeck`. A program missing from that `PATH` is named as such, rather than with every folder searched.
