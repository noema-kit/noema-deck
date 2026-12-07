# Development

## Run

Requires Rust 1.95, which `rust-toolchain.toml` selects, Node.js 22.17 or later for the interface, and Claude Code, Codex or Antigravity sessions on this machine.

```sh
cargo run -p noema-deck         # the desktop window
cargo run -- serve              # the same map at http://127.0.0.1:4270
cargo run -- sessions           # any command, without the window
cargo run -- monitor            # what the machine is doing, once
cargo run -- monitor --host lab # the same for a host, over SSH
```

Plain `cargo` commands leave the window out, because it pulls in a web view. Name it with `-p noema-deck`, or use `--workspace`. The first build takes a few minutes, because development builds optimise the core and every dependency.

The interface in `ui/` is TypeScript, which `scripts/ui.sh` checks and builds into `ui/dist`, fetching its packages on first use. Building the window runs it whenever the interface changed, since the app holds `ui/dist` inside itself. `serve` reads `ui/dist` as it runs, so run `scripts/ui.sh` after a change, or leave `npx vite build --watch` running in `ui/`, which rebuilds without checking types. Run `scripts/ui.sh` after deleting `ui/dist` too: nothing else tells the window's build that it is gone.

| Variable | Effect |
| --- | --- |
| `NOEMA_DECK_STORE` | The store file, in place of the per-user one. `--store` does the same. |
| `NOEMA_DECK_CLAUDE` | The Claude Code executable, when it is not `claude` on the `PATH`. |
| `CLAUDE_CONFIG_DIR` | Where Claude Code keeps its sessions, as Claude Code itself reads it. |
| `NOEMA_DECK_CODEX` | The Codex executable, when it is not `codex` on the `PATH`. |
| `CODEX_HOME` | Where Codex keeps its sessions, as Codex itself reads it. |
| `NOEMA_DECK_ANTIGRAVITY` | The Antigravity CLI executable, when it is not `agy` on the `PATH`. |
| `NOEMA_DECK_ANTIGRAVITY_HOME` | Where Deck reads Antigravity's conversations, in place of `~/.gemini/antigravity-cli`. `agy` itself does not read it. |
| `NOEMA_DECK_SSH` | The program Deck reaches hosts with, when it is not `ssh` on the `PATH`. |
| `NOEMA_DECK_SSH_CONFIG` | The file Deck reads hosts from, in place of `~/.ssh/config`. `ssh` itself does not read it. |
| `NOEMA_DECK_SECURITY` | The program Deck keeps hosts' passwords with, in place of the macOS Keychain's `/usr/bin/security`. |

## Check

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
scripts/selftest.sh
```

`scripts/selftest.sh` builds the interface first, and that build fails on a type error. `npm run check` in `ui/` checks the types alone.

The self-test drives the map, the session list, terminal tabs and groups, the side panel, the monitor, a new session, an import, hosts, Settings with its Profile, Agents, Usage and Hosts pages, chats of every agent, one on a host, the Web section, and shortcuts from inside the page. It uses a fixture store, fixture sessions with a reply's tokens each, a small Git repository, an `ssh` config that names one host, and stand-ins for Claude Code, Codex, Antigravity, `ssh`, which runs what it is given on this machine, gives each host a Claude Code folder of its own and wants a password of one host, the Keychain, and the program that opens links, so it changes nothing of yours, and reads only what this machine is doing, for the monitor. It shortens Deck's waits on panes (`timing` in `ui/src/app/state.ts`), and each step that tests one waits it out, so a run takes about half a minute. The steps build on one another, so they run as a whole.

`scripts/stand-ins/chat/` keeps one short real turn of each agent in its structured mode, with the same turn's record beside it: Claude Code 2.1.333 (`claude -p` on `stream-json`), Codex 0.172.0 (`codex app-server`) and Antigravity 1.5.21 (`agy acp`). In each the agent reads a file, changes it and runs a command, asking leave on the way; Claude Code asks a question first. The core's chat tests read them. Before they were kept, the folder became `/work/demo` and the home `/Users/me`, the lists of tools, commands and models were cut to a few, and what told of the account, the machine, its MCP servers and its hooks was taken out; of Codex's rollout only its events are kept. Record them again when an agent changes what it sends.

The scripts beside them stand in for each agent in the self-test, playing the kept turn for each message under IDs of their own:

- `claude` answers the greeting as the agent did, says what it runs with and changes it when asked, waits where the agent was given an answer, and ends the turn when told to stop. Told of a plan, it first makes a task list, starts background work and offers a shell block to run; it tells how full its context is, stops background work and puts files back. On a host it keeps the session's record there.
- `codex` starts, resumes or forks a thread, lists two models and no skills, and tells how full the context is.
- `agy` speaks ACP: it opens a session that `agy` lists and adds the kept transcript to the conversation's. Run as `agy named`, it stands for an agent named in Settings, whose sessions nothing lists and which replays a session it loads, or fails to load one it kept nothing of.

The task list, background work, sub-agents, context use, file rewind and forks were seen on Claude Code 2.1.333 and Codex 0.172.0 and are tested from their shapes, not from kept turns.

By default the local server gives the page to a headless Chrome, so no window opens and nothing takes your focus; `CHROME` names another Chromium browser. `scripts/selftest.sh window` runs it in the real desktop window instead, which also proves what only the window does: its commands, its version and zooming. Run that before a release, with the window in front and your hands off it: out of sight a page's timers run slow, so the run stops and says so. The last line of the report gives the time a run took.

## Performance

`scripts/perf.sh` measures release builds on made-up records: about 500 Claude Code and 250 Codex sessions over 30 folders, with a 400-turn, a 120-turn and a 150-turn Codex chat of prose, lists, code, tables, math, thinking and tool calls. `SCALE=2` doubles the counts. It reports:

- **Cold commands:** how long `sessions`, `search` and `usage` take and the most memory each holds.
- **Operations:** the core's answers as the page asks for them, then opening chats and shells, switching tabs and views, hiding the list, scrolling a long chat, typing and closing panes. Each is timed from inside the page to the frame painted after it (`ui/src/test/perf.ts`), with its median and the longest gap between frames while it ran.
- **The page:** how many elements it holds and its script heap, as it starts, with seven panes open, once they are closed, and after a long chat has opened and closed three times.
- **Memory and storage:** the most the core and the page hold, sampled twice a second, and the store's size.

The last line names a JSON copy of the operations and sizes, to compare runs. Headless Chrome paints at most every 16.7 ms, so an operation within a frame or two of that costs little; one with a worst frame well past it stalled. `scripts/perf.sh window` times the desktop window instead, where WebKit's costs differ: its style work grows with the number of elements, and its terminals' WebGL contexts take graphics memory.

## Screenshots

`scripts/screenshots.sh` retakes the images in `docs/images`. It builds a made-up world, with domains, sessions of every agent, a year of tokens, a profile and one session's turn for the chat beside its changes, and photographs it in a headless Chrome, light and dark, so nothing of yours shows. It needs macOS, for `sips`, Chrome, `python3` and `node`.

## Release

Set the version in `Cargo.toml` and `crates/noema-deck/tauri.conf.json`, commit, then push a tag that names it, with the release notes as its message:

```sh
git tag -a v0.1.1 -F notes.md
git push origin v0.1.1
```

The message's first line is its title, such as `Noema Deck 0.1.1`, and the rest becomes the notes. Git drops lines that start with `#`, so use bold words, not headings. The Release workflow builds one app for Apple silicon and Intel, packs it in a disk image and publishes it as the tag's release, with those notes and a link to the commits. The app is signed ad hoc, not with a Developer ID, and is not notarised. To build the same disk image here for this Mac alone:

```sh
cd crates/noema-deck && npx @tauri-apps/cli@2.12.6 build --bundles app,dmg
```

## Conventions

- **Rules live in the core.** A new behaviour starts as a core function with a test. The interface only draws.
- **Errors** are `anyhow` results whose message can be shown to a person as it stands.
- **Comments** say why. A doc comment says what a caller needs to know.
- **Commits** take an imperative subject of at most 72 characters and hold one logical change.

## Vendored and generated files

| Files | Note |
| --- | --- |
| `ui/dist`, `ui/node_modules` | The built interface and its packages. Neither is committed. |
| `ui/package.json` | Pins CodeMirror's and Lezer's packages to exact versions, for the side panel's editor and Markdown, and KaTeX's and Mermaid's, for its math and diagrams. It also pins xterm.js and its fit, WebGL, search and grapheme add-ons to exact versions of the 6.1 line, which is published only as pre-releases so far. Deck needs it: it is the first to tell a program of keys in full, which every agent asks for, and to keep a character an input method types with ⇧, and the grapheme add-on of the 6.0 line gives some emoji one cell. Move to 6.1.0 once it is released. `ui/src/terminal/xterm.ts` names the parts Deck reaches that xterm.js does not publish, so run the self-test after changing a version. The app carries their MIT licences in `licenses/`. |
| `crates/noema-deck/icons/*.png`, `icon.icns` | Rendered from `icon.svg`, the Noema Kit mark, by `scripts/icons.sh`, which needs `rsvg-convert`. `ui/public/icon.svg` is the same mark with the margin cut away. |
