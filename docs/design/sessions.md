# Sessions

A session is the agent's own; Deck starts, finds, names and follows it. [Architecture › Agents](../architecture/agents.md) says how Deck reads and runs each agent's sessions.

## Starting and adding

- **New session.** A card: the agents side by side, the domain and, where there are [hosts](hosts.md), the machine as menus, an optional name, the folder with the choice of chat or terminal and Start, and Add existing sessions… at its foot. The agent is remembered for next time, unless Settings › General names one to offer first; the face is a chat or a terminal, as Settings says first, and an agent named in Settings has only a chat. The session is assigned at once, and Claude Code takes the name as `--name`. Where the card opens depends on what asked for it:
  - **⌘N, the command center and a domain panel's Start here** open it in the middle of the window, over it dimmed as the command center stands, the same whether the list shows or not.
  - **The list** opens it under its New session row, and a domain's **New session here** under that domain, aimed at it. A second click on the row, Escape or a click elsewhere puts it away.
  - **A strip's +** opens a menu instead, where its tabs are, which starts a shell or a session of one agent at a click, in the folder its tab in front works in; see [Terminal](terminal.md).
- **Agents that choose the ID.** Codex and Antigravity choose the session's ID themselves, so Deck follows the first new session of that agent in that folder and names it once the agent has stored it. Each stores a session at its first prompt, so one closed before then is dropped, as is one still waiting when Deck quit, though its agent told the ID already: Deck notes the sessions it started and the agents have not stored, of every agent, and at its next start drops those still not listed. While one waits, another new session of that agent in that folder is refused, as Deck could not tell the two apart.
- **Mode.** Sessions Deck opens or starts run in Auto mode, which asks only for what looks risky: Claude Code's Auto, Codex's Approve for me and Antigravity's Auto. The mode chip changes it, or in a terminal ⇧⇥, or `/permissions` in Codex.
- **Add existing.** A picker over every agent's history, for one agent or all, from a domain's panel or from **New session**, for the domain chosen there.

## Finding and naming

- **Session menu.** Right-click a session, in the list, a domain's panel or on its tab: open it as a chat or a terminal, beside or below; fork it (Claude Code and Codex); rename it; copy its ID or resume command; show its folder in Finder; remove it from the domain, or stop and close it.
- **Search.** The list's search and the picker's find a session by its title, folder or agent as you type, and a moment later by what was said in it: what you typed and what the agent answered, in any letters' case. Such a session shows the first place the phrase was said beneath its title. What tools printed is not searched. [Architecture › Search](../architecture/search.md) says how.
- **Titles.** The agent's own title or name, else the first prompt, else, for Claude Code, the first command, such as `/login`.
- **Renaming.** A double click on a row or a pane's title. Deck writes the name where the agent keeps it, as its own renaming does, so both agree.

## State

Claude Code and Antigravity say what they are doing, and Deck shows it: active while one works, waiting while it needs your permission, your answer or a sign-in, and ready once it finished out of sight. A waiting session takes the theme's warning colour, says what it waits for under the pointer, and puts a dot of that colour on the terminal button, where a ready one puts its own. Of a program that says nothing, such as Codex or a shell, Deck knows only the output: active while it writes, quiet after three seconds, and ready when it fell quiet with output nobody saw.

## Reopening and quitting

- **Reopening.** Open panes come back at the next start, tiled as they were. Run again restarts an ended pane in its place.
- **Quitting.** What a pane runs carries on while it has work: an agent mid-reply finishes it, one waiting for your answer waits for it, and a shell finishes its command. The pane comes back with what happened meanwhile. Agents and shells with nothing to do stop when Deck quits, and start again on their session.
