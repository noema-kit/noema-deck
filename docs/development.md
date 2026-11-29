# Development

## Run

Requires Rust 1.95, which `rust-toolchain.toml` selects, and Claude Code, Codex or Antigravity sessions on this machine.

```sh
cargo run -p noema-deck         # the desktop window
cargo run -- serve              # the same map at http://127.0.0.1:4270
cargo run -- sessions           # any command, without the window
cargo run -- monitor            # what the machine is doing, once
```

Plain `cargo` commands leave the window out, because it pulls in a web view. Name it with `-p noema-deck`, or use `--workspace`. The first build takes a few minutes, because development builds optimise the core and every dependency.

| Variable | Effect |
| --- | --- |
| `NOEMA_DECK_STORE` | The store file, in place of the per-user one. `--store` does the same. |
| `NOEMA_DECK_CLAUDE` | The Claude Code executable, when it is not `claude` on the `PATH`. |
| `CLAUDE_CONFIG_DIR` | Where Claude Code keeps its sessions, as Claude Code itself reads it. |
| `NOEMA_DECK_CODEX` | The Codex executable, when it is not `codex` on the `PATH`. |
| `CODEX_HOME` | Where Codex keeps its sessions, as Codex itself reads it. |
| `NOEMA_DECK_ANTIGRAVITY` | The Antigravity CLI executable, when it is not `agy` on the `PATH`. |
| `NOEMA_DECK_ANTIGRAVITY_HOME` | Where Deck reads Antigravity's conversations, in place of `~/.gemini/antigravity-cli`. `agy` itself does not read it. |

## Check

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
scripts/selftest.sh
```

The self-test drives the map, the session list, terminal panes, the monitor, a new session, an import, Settings with its Profile and Usage pages, and shortcuts from inside the page. It uses a fixture store, fixture sessions with a reply's tokens each, and stand-ins for Claude Code, Codex and Antigravity, so it changes nothing of yours, and reads only what this machine is doing, for the monitor. It shortens Deck's waits on panes (`timing` in `ui/app.js`), and each step that tests one waits it out, so a run takes about fifteen seconds. The steps build on one another, so they run as a whole.

By default the local server gives the page to a headless Chrome, so no window opens and nothing takes your focus; `CHROME` names another Chromium browser. `scripts/selftest.sh window` runs it in the real desktop window instead, which also proves what only the window does: its commands, its version and zooming. Run that before a release.

## Screenshots

`scripts/screenshots.sh` retakes the images in `docs/images`. It builds a made-up world, with domains, sessions of every agent, a year of tokens and a profile, and photographs it in a headless Chrome, so nothing of yours shows. It needs `python3` and `node`.

## Release

Set the version in `Cargo.toml` and `crates/noema-deck/tauri.conf.json`, commit, then push a tag that names it:

```sh
git tag v0.1.0
git push origin v0.1.0
```

The Release workflow builds one app for Apple silicon and Intel, packs it in a disk image and publishes it as the tag's release, with notes drawn from the commits. The app is signed ad hoc, not with a Developer ID, and is not notarised. To build the same disk image here for this Mac alone:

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
| `ui/vendor/xterm*` | xterm.js with its fit and WebGL add-ons. [Source and licence](../ui/vendor/xterm.SOURCE.md) |
| `crates/noema-deck/icons/*.png`, `icon.icns` | Rendered from `icon.svg`, the Noema Kit mark, by `scripts/icons.sh`, which needs `rsvg-convert`. `ui/icon.svg` is the same mark with the margin cut away. |
