# Design

Noema ADE is an agentic development environment for the age of agents, built around the agent session rather than the file. It sorts Claude Code, Codex and Antigravity sessions by domain, runs them as chats or in tabbed terminal panes beside the files they work on, on this machine or on a host over SSH, and shows what either is doing meanwhile. [Architecture](../architecture/README.md) says how it is built.

| Page | Covers |
| --- | --- |
| [Window](window.md) | The session list, the three views, keys and zoom, and the map |
| [Sessions](sessions.md) | Starting, adding, searching, renaming, state and quitting |
| [Terminal](terminal.md) | Tabs and groups, keys, colours and the environment of a pane |
| [Side panel](side-panel.md) | Changes, Files and Web beside the terminal, and files opened from elsewhere |
| [Chat](chat.md) | A session as a chat: typing, asks, rows, forks and following |
| [Hosts](hosts.md) | Machines reached over SSH |
| [Monitor](monitor.md) | What the machine or a host is doing, and what panes cost |
| [Settings](settings.md) | Settings' pages, Profile, Usage and themes |

## Principles

- **Agent-centric.** The agent session is the unit of work. An IDE centres on the file; ADE centres on the session: what it is about, how it runs and what it changed.
- **Agents own their sessions.** ADE keeps no copy of a session: its terminal is the agent's own interface, and its chat draws the agent's own record. ADE stores only where each session belongs.
- **Opt in.** A session appears once it is assigned to a domain, so the map holds only work worth keeping.
- **One place for each rule.** The core decides everything. The interface sends requests and draws what comes back.
- **Fit in, don't take over.** Panes run the login shell with its own environment and say they are ADE's own terminal. The look uses installed fonts, follows the system's light and dark, and every shortcut can move.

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

## Later

- Themes loaded from outside the app
- A prompt per domain, inherited by its subdomains
- Skills, system load and memory per domain
- Links between sessions: fork, reference and handoff
- On hosts: Codex and Antigravity sessions, files and changes, and programs that outlive a dropped connection
- Holding what was typed for a chat's next turn while ADE is closed
