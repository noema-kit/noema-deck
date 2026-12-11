<p align="center">
  <img src="crates/noema-ade/icons/icon.png" width="112" alt="">
</p>

<h1 align="center">Noema ADE</h1>

<p align="center">
  <b>The agent-centric development environment for the age of agents.</b><br>
  Claude Code, Codex, Antigravity and any ACP agent in one window: sorted by topic, run as chat or terminal, here or over SSH.
</p>

<p align="center">
  <a href="https://github.com/noema-kit/noema-ade/releases/latest"><img src="https://img.shields.io/github/v/release/noema-kit/noema-ade?label=release" alt="Latest release"></a>
  <img src="https://img.shields.io/badge/platform-macOS-lightgrey" alt="macOS">
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-MIT-blue" alt="MIT licence"></a>
</p>

<p align="center">
  <a href="https://github.com/noema-kit/noema-ade/releases/latest">Download</a> ·
  <a href="docs/design/README.md">Design</a> ·
  <a href="docs/architecture/README.md">Architecture</a> ·
  <a href="docs/themes.md">Themes</a>
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/map-dark.jpg">
  <img src="docs/images/map-light.jpg" alt="The domain tree on the left, the map of domains in the middle and the Kernel domain's sessions on the right">
</picture>

## Why an ADE

An IDE is built around files: you write the code and tools assist. In the age of agents, agents write and run the code, and the work lives in their sessions, which each agent keeps as a flat history of its own.

Noema ADE, an agentic development environment, puts the agent session at the centre. It adds one idea, **domains**, to sort every agent's sessions by topic, and runs each session in one window beside the files, changes and machine it works on.

| | |
| --- | --- |
| **Topic map** | Sessions of every agent in nested domains. Size shows how many, colour how recent. |
| **Agent-native** | Your agents' own CLIs and records, with your own sign-in. No copies, no wrappers. |
| **Chat or terminal** | One session, two faces, one key (⇧⌘J). Read any past session as a chat at once. |
| **Keeps working** | An agent finishes its turn after ADE quits, and a shell in the background runs on. Tabs come back as you left them. |
| **One window** | Changes, files, served pages, monitor and usage beside the agent. |
| **Local** | One SQLite file. Passwords in the Keychain only. Nothing installed on hosts. |

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/chat-dark.jpg">
  <img src="docs/images/chat-light.jpg" alt="A Claude Code session as a chat: the question, the agent's work folded to one line, a reply with a list and code, and the composer; beside it, Changes shows the edit">
</picture>

## Features

| | |
| --- | --- |
| **Map** | Nested domains with several parents · recency colours · arrange by depth · drag to assign · a menu per session · a command center that remembers |
| **Chat** | Smooth streaming · work folded per reply, with its screenshots · task list with sub-agents and background work · live activity · question cards and asks answered in place · Codex's Plan mode · model changes with the next message · `/` commands · `@` files · pictures · fork from any turn · put files back · a ring for the model's plan limit · Codex's citations and thought headings |
| **Terminal** | Tabs and tiles · a + for a shell or any agent where a tab works · drag to split · shells in the background · reopened on start · agents' colours follow light and dark · your prompt's colours kept |
| **Side panel** | Changes against any base or worktree, with line notes for the agent · Files with Markdown preview, live editing and Vim keys · Web for served pages |
| **Hosts** | Your `ssh` config · one shared connection · Keychain passwords · Claude Code chats and the monitor on a host |
| **Search** | Titles and everything said, across agents |
| **Monitor** | Processors, memory, graphics, disks and network · busiest processes · per pane |
| **Usage** | Plan limits · tokens by day, model and session · a year of activity |
| **Look** | Light, dark and Galaxy · any installed font · chat text size and width · zoom · rebindable keys |
| **CLI** | List, search, open, rename and assign sessions · tokens · the machine |

<table>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/terminal-dark.jpg">
        <img src="docs/images/terminal-light.jpg" alt="Three tiled terminal panes: an editor, a commit history and a file count">
      </picture>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/usage-dark.jpg">
        <img src="docs/images/usage-light.jpg" alt="Settings, Usage, Analytics: tokens by day stacked by agent, and the sessions that used the most">
      </picture>
    </td>
  </tr>
  <tr>
    <td align="center"><b>Tiles</b><br>Sessions and shells in rows and columns.</td>
    <td align="center"><b>Usage</b><br>Tokens by day, agent, model and session.</td>
  </tr>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/profile-dark.jpg">
        <img src="docs/images/profile-light.jpg" alt="Settings, Profile: a name, lifetime figures and a year of token activity">
      </picture>
    </td>
    <td width="50%">
      <img src="docs/images/galaxy.jpg" alt="ADE in the Galaxy theme, with domains drawn as stars">
    </td>
  </tr>
  <tr>
    <td align="center"><b>Profile</b><br>A year of activity, on this machine.</td>
    <td align="center"><b>Galaxy</b><br>Domains as stars. <a href="docs/themes.md">Make a theme.</a></td>
  </tr>
</table>

## Install

Download the disk image from [Releases](https://github.com/noema-kit/noema-ade/releases/latest) and move ADE to Applications. It is not notarised: open it once, then choose **Open Anyway** in System Settings › Privacy & Security, or run `xattr -dr com.apple.quarantine "/Applications/Noema ADE.app"`.

Needs one of [Claude Code](https://github.com/anthropics/claude-code), [Codex](https://github.com/openai/codex) or the Antigravity CLI (`agy`).

Build with Rust 1.95 and Node.js 22.17 or later:

```sh
cargo run -p noema-ade     # the desktop app
scripts/ui.sh               # build the interface for serve
cargo run -- serve          # the interface at http://127.0.0.1:4270
cargo run -- --help         # the command-line tool
```

## Get started

1. **Add a domain.** Double-click the map. A folder path imports its tree.
2. **Add sessions.** **New session** (⌘N) with any agent, a strip's **+** where its tab works, or **Add existing**.
3. **Work.** Click a session to open it. ⇧⌘J turns chat and terminal, ⌃⌘V splits, ⇧⌘P runs a command, ⌘P goes to a tab, ⌘/ lists every shortcut.

## How it works

- **Agents own the sessions.** Terminals run `claude --resume`, `codex resume` or `agy --conversation`; chats drive Claude Code's stream-json, `codex app-server` or ACP. ADE stores only domains, links and assignments.
- **The core owns the rules.** A Rust core answers every request with a snapshot. The window and a local web server pass requests through; the interface only draws. [Architecture](docs/architecture/README.md) maps the crates, the core's modules and the page's folders.
- **Nothing extra.** HTML and TypeScript without a framework, your login shell, your installed fonts.

## Documentation

| | |
| --- | --- |
| [Design](docs/design/README.md) | What ADE does, and why |
| [Architecture](docs/architecture/README.md) | How it is built |
| [Themes](docs/themes.md) | How to make a theme |
| [Development](docs/development.md) | Building, testing and releasing |
| [Index](docs/README.md) | Every page in one list |

ADE is the first tool of [Noema Kit](https://github.com/noema-kit), a set of tools for an AI-native personal knowledge system.

## Licence

[MIT](LICENSE)
