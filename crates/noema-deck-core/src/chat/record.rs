//! A session's record, read a stretch at a time, here or on a host: the
//! last turns as a chat opens, what came since as it follows, and a
//! picture or the place a fork holds when asked.

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

use anyhow::{Context, Result, bail};

use super::{By, Event, Item, Picture, Point, Reply, Row, Source, decode::lines};
use crate::agent::Agent;

/// How far back a first reading looks for a turn's start, in bytes, and the
/// furthest it looks when none is nearer.
const NEAR: u64 = 1 << 20;
const FAR: u64 = 64 << 20;

/// What one line of a record tells, where the line starts, and whether a turn starts with it.
struct Line {
    at: u64,
    turn: bool,
    events: Vec<Event>,
}

/// Reads a stretch of `agent`'s record, as [`Request::Read`](super::Request::Read) asks.
pub fn read(
    agent: Agent,
    record: &Source,
    from: Option<u64>,
    before: Option<u64>,
    seen: u64,
) -> Result<Reply> {
    // A record Codex compressed has gone idle, and does not grow.
    if let Some(from) = from.filter(|_| compressed(&record.path)) {
        return Ok(reply(Vec::new(), from, seen.max(from)));
    }
    read_in(agent, &mut Record::open(record)?, from, before, seen)
}

/// A record kept anywhere, to be read a stretch at a time: on this machine,
/// or on a host.
pub trait Stretches {
    /// Where it ends: how long it is, in bytes.
    fn end(&self) -> u64;
    /// The bytes between `from` and `to`.
    fn bytes(&mut self, from: u64, to: u64) -> Result<Vec<u8>>;
}

/// Reads a stretch of `file`, `agent`'s record, as [`Request::Read`](super::Request::Read) asks. A
/// first reading starts at a turn, so that what shows is whole, and looks
/// further back for one only when none is near.
pub fn read_in(
    agent: Agent,
    file: &mut dyn Stretches,
    from: Option<u64>,
    before: Option<u64>,
    seen: u64,
) -> Result<Reply> {
    let end = file.end();
    if let Some(from) = from.filter(|from| *from <= end) {
        let grown = end > seen;
        let lines = if grown { stretch(agent, file, from, end)? } else { Vec::new() };
        return Ok(reply(lines, from, end));
    }
    let to = before.map_or(end, |before| before.min(end));
    let mut span = NEAR;
    loop {
        let start = to.saturating_sub(span);
        let lines = stretch(agent, file, start, to)?;
        // The first line of a stretch that starts mid-record is the rest of one.
        let whole = lines.iter().skip(usize::from(start > 0));
        let cut = match whole.clone().find(|line| line.turn) {
            _ if start == 0 => 0,
            Some(line) => line.at,
            None if span < FAR => {
                span *= 4;
                continue;
            }
            None => whole.clone().next().map_or(to, |line| line.at),
        };
        return Ok(reply(lines.into_iter().filter(|line| line.at >= cut).collect(), cut, to));
    }
}

fn reply(lines: Vec<Line>, from: u64, to: u64) -> Reply {
    let turn = lines.iter().rev().find(|line| line.turn).map_or(from, |line| line.at);
    let events = lines.into_iter().flat_map(|line| line.events).collect();
    Reply { events, from, turn, to, picture: None }
}

/// The picture `agent`'s record holds, as [`Request::Picture`](super::Request::Picture) asks. A
/// chat's events only count a message's pictures, each of which may be
/// megabytes, and one is read when it is to be shown.
pub fn picture(agent: Agent, record: &Source, row: &str, nth: usize, from: u64) -> Result<Picture> {
    let chat = agent.behaviour();
    let mut file = Record::open(record)?;
    let bytes = file.bytes(from, file.end())?;
    let found = lines(&bytes).find_map(|line| chat.picture(line, row, nth));
    found.context("The record no longer holds that picture")
}

/// Where a fork of the session `record` holds, from the row `row` the person
/// said on: what the agent takes to resume it only that far, or none when
/// nothing came before the row; and what the session ran with by then,
/// where its record says.
pub fn fork_point(agent: Agent, record: &Source, row: &str) -> Result<Point> {
    let mut file = Record::open(record)?;
    let bytes = file.bytes(0, file.end())?;
    let Some(point) = agent.behaviour().fork_point(&bytes, row)? else {
        bail!(if row.is_empty() {
            "The session has nothing to fork yet"
        } else {
            "The record no longer holds that message"
        })
    };
    Ok(point)
}

/// Whether Codex compressed the record at `path`.
pub(crate) fn compressed(path: &Path) -> bool {
    path.extension().is_some_and(|extension| extension == "zst")
}

/// A record to read stretches of: a file, read where asked, or one Codex
/// compressed, read whole.
enum Record {
    File(File, u64),
    Whole(Vec<u8>),
}

impl Record {
    /// A record continuing others is read whole, after what it continues.
    fn open(source: &Source) -> Result<Self> {
        let mut bytes = Vec::new();
        for (base, end) in &source.bases {
            let mut stretch = Self::file(base)?;
            bytes.extend(stretch.bytes(0, *end)?);
        }
        let own = Self::file(&source.path)?;
        Ok(match own {
            Self::File(..) if source.bases.is_empty() => own,
            mut own => {
                bytes.extend(own.bytes(0, own.end())?);
                Self::Whole(bytes)
            }
        })
    }

    fn file(path: &Path) -> Result<Self> {
        let unread = || format!("Read {}", path.display());
        let file = File::open(path).with_context(unread)?;
        if compressed(path) {
            let mut bytes = Vec::new();
            zstd::Decoder::new(file)?.read_to_end(&mut bytes).with_context(unread)?;
            return Ok(Self::Whole(bytes));
        }
        let end = file.metadata()?.len();
        Ok(Self::File(file, end))
    }
}

impl Stretches for Record {
    fn end(&self) -> u64 {
        match self {
            Self::File(_, end) => *end,
            Self::Whole(bytes) => bytes.len() as u64,
        }
    }

    fn bytes(&mut self, from: u64, to: u64) -> Result<Vec<u8>> {
        match self {
            Self::File(file, _) => {
                let mut bytes = Vec::new();
                file.seek(SeekFrom::Start(from))?;
                file.take(to.saturating_sub(from)).read_to_end(&mut bytes)?;
                Ok(bytes)
            }
            Self::Whole(bytes) => {
                let at = |place: u64| usize::try_from(place).unwrap_or(usize::MAX).min(bytes.len());
                Ok(bytes[at(from)..at(to).max(at(from))].to_vec())
            }
        }
    }
}

/// What the lines of `file` between `from` and `to` tell, read in order.
fn stretch(agent: Agent, file: &mut dyn Stretches, from: u64, to: u64) -> Result<Vec<Line>> {
    let bytes = file.bytes(from, to)?;
    let mut decoder = agent.behaviour().decoder();
    let mut at = from;
    let mut lines = Vec::new();
    for line in bytes.split_inclusive(|byte| *byte == b'\n') {
        let events = std::str::from_utf8(line).map(|line| decoder.read(line)).unwrap_or_default();
        let turn = events.iter().any(|event| {
            matches!(
                event,
                Event::Item(Item { row: Row::Said { by: By::You, .. }, within: None, .. })
            )
        });
        lines.push(Line { at, turn, events });
        at += line.len() as u64;
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use anyhow::Result;
    use serde_json::json;

    use super::*;

    /// What the person and the agent said in `reply`, in order.
    fn said_in(reply: &Reply) -> Vec<&str> {
        fn text(event: &Event) -> Option<&str> {
            match event {
                Event::Item(Item { row: Row::Said { text, .. }, .. }) => Some(text),
                _ => None,
            }
        }
        reply.events.iter().filter_map(text).collect()
    }

    #[test]
    fn a_record_is_read_from_its_end_a_turn_at_a_time_and_followed_as_it_grows() -> Result<()> {
        let dir = tempfile::TempDir::new()?;
        let record = dir.path().join("session.jsonl");
        let you = |n: u8| {
            format!(
                r#"{{"type":"user","uuid":"u{n}","message":{{"role":"user","content":"Ask {n}"}}}}"#
            )
        };
        let agent = |n: u8| {
            format!(
                r#"{{"type":"assistant","message":{{"id":"m{n}","content":[{{"type":"text","text":"Answer {n}"}}]}}}}"#
            )
        };
        // After each turn lies more than a first reading looks through at once.
        let other = format!(r#"{{"type":"attachment","pad":"{}"}}"#, "x".repeat(3 << 20));
        let turns: Vec<String> = (1..=3).flat_map(|n| [you(n), agent(n), other.clone()]).collect();
        std::fs::write(&record, turns.join("\n") + "\n")?;

        let last = read(Agent::Claude, &record.as_path().into(), None, None, 0)?;
        assert_eq!(said_in(&last), ["Ask 3", "Answer 3"]);
        assert_eq!((last.turn, last.to), (last.from, std::fs::metadata(&record)?.len()));
        let before = read(Agent::Claude, &record.as_path().into(), None, Some(last.from), 0)?;
        assert_eq!((said_in(&before), before.to), (vec!["Ask 2", "Answer 2"], last.from));
        let first = read(Agent::Claude, &record.as_path().into(), None, Some(before.from), 0)?;
        assert_eq!((said_in(&first), first.from), (vec!["Ask 1", "Answer 1"], 0));

        // Nothing is read again until the record grows, and then its last turn is told whole.
        let same = read(Agent::Claude, &record.as_path().into(), Some(last.turn), None, last.to)?;
        assert_eq!((same.events.len(), same.from, same.to), (0, last.turn, last.to));
        let mut grown = std::fs::OpenOptions::new().append(true).open(&record)?;
        std::io::Write::write_all(&mut grown, (agent(4) + "\n" + &you(5) + "\n").as_bytes())?;
        let more = read(Agent::Claude, &record.as_path().into(), Some(last.turn), None, last.to)?;
        assert_eq!(said_in(&more), ["Ask 3", "Answer 3", "Answer 4", "Ask 5"]);
        assert!(more.turn > last.turn && more.to > last.to);
        // A record shorter than where it was followed from is read from its end again.
        std::fs::write(&record, you(6) + "\n")?;
        assert_eq!(
            said_in(&read(
                Agent::Claude,
                &record.as_path().into(),
                Some(more.turn),
                None,
                more.to
            )?),
            ["Ask 6"]
        );
        Ok(())
    }

    #[test]
    fn a_picture_is_read_from_the_record_when_asked_for() -> Result<()> {
        let dir = tempfile::TempDir::new()?;
        let record = dir.path().join("session.jsonl");
        let image = |data: &str| json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": data } });
        let said = |uuid: &str, blocks: serde_json::Value| {
            json!({ "type": "user", "uuid": uuid, "message": { "role": "user", "content": blocks } })
                .to_string()
        };
        let first =
            said("u1", json!([{ "type": "text", "text": "Two" }, image("b25l"), image("dHdv")]));
        let second = said("u2", json!([image("dGhyZWU=")]));
        std::fs::write(&record, format!("{first}\n{second}\n"))?;

        let found = picture(Agent::Claude, &record.as_path().into(), "u1", 1, 0)?;
        assert_eq!((found.kind.as_str(), found.data.as_str()), ("image/png", "dHdv"));
        // Only what lies from where the chat has read is looked through.
        let from = first.len() as u64 + 1;
        assert_eq!(
            picture(Agent::Claude, &record.as_path().into(), "u2", 0, from)?.data,
            "dGhyZWU="
        );
        assert!(picture(Agent::Claude, &record.as_path().into(), "u1", 0, from).is_err());
        assert!(picture(Agent::Claude, &record.as_path().into(), "u2", 1, 0).is_err());
        let events = read(Agent::Claude, &record.as_path().into(), None, None, 0)?.events;
        let counted: Vec<_> = events
            .iter()
            .filter_map(|event| match event {
                Event::Item(Item { row: Row::Said { pictures, .. }, .. }) => Some(*pictures),
                _ => None,
            })
            .collect();
        assert_eq!(counted, [2, 1]);
        Ok(())
    }

    #[test]
    fn a_fork_is_read_after_the_stretch_of_the_record_it_continues() -> Result<()> {
        let dir = tempfile::TempDir::new()?;
        let said = |id: &str, text: &str| {
            json!({ "type": "event_msg", "payload": { "type": "item_completed", "item":
                { "type": "UserMessage", "id": id, "content": [{ "type": "text", "text": text }] } } })
            .to_string()
                + "\n"
        };
        let (parent, fork) = (dir.path().join("parent.jsonl"), dir.path().join("fork.jsonl"));
        let kept = said("m1", "First") + &said("m2", "Second");
        std::fs::write(&parent, kept.clone() + &said("m3", "Left behind"))?;
        std::fs::write(&fork, said("m4", "Forked"))?;
        let source = Source { path: fork, bases: vec![(parent, kept.len() as u64)] };
        let all = read(Agent::Codex, &source, Some(0), None, 0)?;
        assert_eq!(said_in(&all), ["First", "Second", "Forked"]);
        assert_eq!(all.to, (kept.len() + said("m4", "Forked").len()) as u64);
        Ok(())
    }
}
