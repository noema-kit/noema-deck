//! A pane's keeper is this program started again, and outlives the Deck that
//! started it.

use std::{
    env,
    path::PathBuf,
    process::Command,
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};
use noema_deck_core::{
    Launch,
    pane::{Kind, PaneId, Panes},
};

/// Reads until `text` has come, for up to ten seconds, and answers all that came.
fn read_until(panes: &Panes, pane: PaneId, text: &str) -> Result<String> {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut read = String::new();
    while !read.contains(text) {
        ensure!(Instant::now() < deadline, "{text:?} did not come: {read:?}");
        read += &panes.read(pane, Duration::from_millis(200))?.0;
    }
    Ok(read)
}

fn alive(pid: &str) -> Result<bool> {
    Ok(Command::new("kill").args(["-0", pid]).output()?.status.success())
}

#[test]
fn a_keeper_runs_on_when_deck_lets_go_and_is_found_again() -> Result<()> {
    let room = tempfile::tempdir()?;
    let keep = room.path().join("keep");
    let program = PathBuf::from(env!("CARGO_BIN_EXE_noema-deck-cli"));
    let working = "printf '\\033]7501;state=working\\007'";
    let script = format!("{working}; echo pid=$$.; read line; echo \"got $line\"; exec sleep 600");
    let launch = Launch {
        folder: env::temp_dir(),
        program: "/bin/sh".into(),
        args: vec!["-c".into(), script],
        env: Vec::new(),
    };

    let panes = Panes::new(keep.clone(), program.clone());
    let (pane, keeper) = panes.open(&launch, None, 24, 80, Kind::Agent)?;
    let text = read_until(&panes, pane, ".")?;
    let pid =
        text.split("pid=").nth(1).and_then(|rest| rest.split('.').next()).context("no pid")?;
    // Deck quits.
    drop(panes);
    thread::sleep(Duration::from_millis(500));
    ensure!(alive(pid)?, "the program stopped with Deck");

    let again = Panes::new(keep, program);
    let (pane, kept) = again.attach(&keeper, 30, 100)?.here().context("the keeper was gone")?;
    ensure!(kept.contains("pid="), "{kept:?}");
    again.write(pane, b"back\n")?;
    read_until(&again, pane, "got back")?;
    again.close(pane);
    for _ in 0..100 {
        if !alive(pid)? {
            return Ok(());
        }
        thread::sleep(Duration::from_millis(50));
    }
    anyhow::bail!("closing the pane left the program running")
}

#[test]
fn a_chats_agent_finishes_the_turn_deck_left_it_in_and_then_ends() -> Result<()> {
    let room = tempfile::tempdir()?;
    let program = PathBuf::from(env!("CARGO_BIN_EXE_noema-deck-cli"));
    // Claude Code ends a turn with a `result` line; an agent speaking ACP by answering the prompt.
    let turns = [
        (r#"{"type":"user"}"#, r#"{"type":"result"}"#),
        (
            r#"{"jsonrpc":"2.0","id":"prompt:1","method":"session/prompt"}"#,
            r#"{"jsonrpc":"2.0","id":"prompt:1","result":{"stopReason":"end_turn"}}"#,
        ),
    ];
    for (given, ended) in turns {
        let script = format!("echo pid=$$.; read line; sleep 1; echo '{ended}'; exec sleep 600");
        let launch = Launch {
            folder: env::temp_dir(),
            program: "/bin/sh".into(),
            args: vec!["-c".into(), script],
            env: Vec::new(),
        };
        let panes = Panes::new(room.path().join("keep"), program.clone());
        let (pane, _) = panes.open(&launch, None, 24, 80, Kind::Chat)?;
        let text = read_until(&panes, pane, ".")?;
        let pid =
            text.split("pid=").nth(1).and_then(|rest| rest.split('.').next()).context("no pid")?;
        panes.write(pane, format!("{given}\n").as_bytes())?;
        // Deck quits mid-turn.
        drop(panes);
        thread::sleep(Duration::from_millis(400));
        ensure!(alive(pid)?, "the agent stopped with Deck, mid-turn: {given}");
        let deadline = Instant::now() + Duration::from_secs(5);
        while alive(pid)? {
            ensure!(Instant::now() < deadline, "the agent ran on after its turn: {given}");
            thread::sleep(Duration::from_millis(50));
        }
    }
    Ok(())
}
