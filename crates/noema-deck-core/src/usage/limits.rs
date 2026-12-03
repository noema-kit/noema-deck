//! Plan limits: how much of each agent's allowance is used, as the agent
//! itself reports it. Deck never reads an agent's login.
//!
//! | Agent | Asked |
//! | --- | --- |
//! | Claude Code | `claude -p /usage`, which Claude Code answers itself without a model, keeping the answer in its state file as `cachedUsageUtilization`. Deck reads that |
//! | Codex | Nothing: every `token_count` event in a rollout carries `rate_limits` |
//! | Antigravity | `agy --print /usage --output-format json`, which `agy` answers without a model |
//!
//! Each agent says how, through its `Usage`; what is here
//! asks each at most so often, and keeps the answers it does not keep itself.

use std::{
    collections::HashMap,
    fs,
    io::Read,
    panic,
    path::PathBuf,
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use anyhow::Result;
use chrono::Local;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use super::Window;
use crate::{
    agent::{Agent, Homes},
    pane::login_environment,
};

/// An agent is asked again only after this long, however often the page asks.
const AGAIN: Duration = Duration::from_mins(2);
/// How long an agent may take to answer.
const WAIT: Duration = Duration::from_secs(45);

/// A request for the plan limits: every agent's, or with `agent` only its
/// own. With `ask`, the agents are asked first.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
pub struct LimitsRequest {
    #[serde(default)]
    pub ask: bool,
    pub agent: Option<Agent>,
}

/// An agent's plan limits, as it last reported them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Plan {
    pub agent: Agent,
    pub limits: Vec<Limit>,
    /// When the agent reported them, in Unix seconds. `None` when it never has.
    pub checked: Option<i64>,
}

/// How much of one allowance is used.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Limit {
    /// The window, and what it covers when the plan has several, such as
    /// `Weekly · Fable`.
    pub name: String,
    /// The share used, in percent.
    pub used: f64,
    /// When the window starts again, in Unix seconds. `None` for one that has
    /// not started.
    pub resets: Option<i64>,
}

/// Asks the agents for their limits, each at most once in `AGAIN`, and
/// keeps the answers an agent does not keep itself. An agent being asked
/// never holds up reading what is already known.
pub struct Asker {
    /// Each agent's turn to be asked.
    asking: HashMap<Agent, Asking>,
    /// The last answers of agents that do not keep their own.
    answers: Mutex<Vec<Plan>>,
    /// Where those answers are kept between runs, as an agent takes some
    /// seconds to give another.
    kept: Option<PathBuf>,
}

/// One agent's turn to be asked: held while it answers, so it is asked once
/// at a time, and when it was last asked.
#[derive(Default)]
struct Asking(Mutex<Option<Instant>>);

impl Asking {
    /// Runs `ask` unless the agent was asked lately, waiting for an answer
    /// already on its way rather than asking twice.
    fn ask(&self, ask: impl FnOnce()) {
        let mut last = self.0.lock();
        if last.is_none_or(|at| at.elapsed() > AGAIN) {
            ask();
            *last = Some(Instant::now());
        }
    }
}

impl Default for Asker {
    fn default() -> Self {
        let asking = Agent::READ.map(|agent| (agent, Asking::default())).into();
        Self { asking, answers: Mutex::default(), kept: None }
    }
}

impl Asker {
    /// An asker that keeps the agents' answers in `file`, and starts from
    /// those kept there.
    #[must_use]
    pub fn keeping(file: PathBuf) -> Self {
        let answers = fs::read(&file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok());
        Self {
            answers: Mutex::new(answers.unwrap_or_default()),
            kept: Some(file),
            ..Self::default()
        }
    }

    /// The limits of each of `agents`, in their order, those asked side by
    /// side. `recorded` reads an agent's limits from its records.
    pub fn plans(
        &self,
        homes: &Homes,
        agents: &[Agent],
        ask: bool,
        recorded: impl Fn(Agent) -> Result<Plan> + Sync,
    ) -> Result<Vec<Plan>> {
        thread::scope(|scope| {
            let plans: Vec<_> = agents
                .iter()
                .map(|agent| scope.spawn(|| self.plan(homes, *agent, ask, &recorded)))
                .collect();
            plans
                .into_iter()
                .map(|plan| plan.join().unwrap_or_else(|panic| panic::resume_unwind(panic)))
                .collect()
        })
    }

    /// `agent`'s limits. With `ask`, unless it was lately, the agent answers
    /// first, which takes it some seconds.
    fn plan(
        &self,
        homes: &Homes,
        agent: Agent,
        ask: bool,
        recorded: impl Fn(Agent) -> Result<Plan>,
    ) -> Result<Plan> {
        let usage = agent.behaviour();
        if usage.limits_recorded() {
            return recorded(agent);
        }
        if let (true, Some(home), Some(asking)) = (ask, homes.of(agent), self.asking.get(&agent)) {
            asking.ask(|| {
                if let Some(limits) = usage.ask_limits(home) {
                    let checked = Some(Local::now().timestamp());
                    self.answered(Plan { agent, limits, checked });
                }
            });
        }
        let answer = || self.answers.lock().iter().find(|plan| plan.agent == agent).cloned();
        Ok(usage.kept_limits().or_else(answer).unwrap_or(Plan { agent, ..Plan::default() }))
    }

    /// Keeps `plan` as its agent's last answer.
    fn answered(&self, plan: Plan) {
        let mut answers = self.answers.lock();
        answers.retain(|known| known.agent != plan.agent);
        answers.push(plan);
        if let (Some(file), Ok(text)) = (&self.kept, serde_json::to_vec(&*answers)) {
            // Not kept is only slower to show next time.
            let _ = fs::write(file, text);
        }
    }
}

/// `agent`'s limits from the windows its records gave: those of the latest
/// record, as older ones may be for another plan. A window that has started
/// again since was not used since, or the agent would have recorded it, so
/// none of it is used.
pub(super) fn recorded<'a>(agent: Agent, windows: impl IntoIterator<Item = &'a Window>) -> Plan {
    let windows: Vec<&Window> = windows.into_iter().collect();
    let last = windows.iter().map(|window| window.seen).max();
    let mut latest: Vec<_> =
        windows.into_iter().filter(|window| Some(window.seen) == last).collect();
    latest.sort_by_key(|window| window.minutes);
    latest.dedup_by_key(|window| window.minutes);
    let now = Local::now().timestamp();
    let limits = latest
        .iter()
        .map(|window| {
            let over = window.resets <= now;
            Limit {
                name: window_name(window.minutes),
                used: if over { 0.0 } else { window.used },
                resets: (!over).then_some(window.resets),
            }
        })
        .collect();
    Plan { agent, limits, checked: last }
}

/// A window's length in words, to the nearest hour.
fn window_name(minutes: u64) -> String {
    match (minutes + 30) / 60 {
        168 => "Weekly".into(),
        hours => format!("{hours}-hour"),
    }
}

/// Runs `program` with `args` in the home folder, in the login shell's
/// environment as a pane is, with each of `env` set or, when `None`, removed,
/// and answers with what it printed, or `None` when
/// it failed or took longer than [`WAIT`]. A desktop app starts without the
/// `PATH` that finds the agent, and without the proxy it may need: `agy`, cut
/// off from its proxy, takes thirty seconds to answer rather than five.
pub(crate) fn run(program: &str, args: &[&str], env: &[(&str, Option<&str>)]) -> Option<Vec<u8>> {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    if let Some(home) = std::env::home_dir() {
        command.current_dir(home);
    }
    if let Some(login) = login_environment() {
        command.envs(login.iter().map(|(name, value)| (name, value)));
    }
    for (name, value) in env {
        match value {
            Some(value) => command.env(name, value),
            None => command.env_remove(name),
        };
    }
    let mut child = command.spawn().ok()?;
    let mut stdout = child.stdout.take()?;
    // What the agent starts in the background can hold the pipe open after it
    // exits, so what it printed is passed on as it comes, not at the pipe's end.
    let (pass, chunks) = mpsc::channel();
    thread::spawn(move || {
        let mut chunk = [0; 8192];
        while let Ok(count @ 1..) = stdout.read(&mut chunk) {
            if pass.send(chunk[..count].to_vec()).is_err() {
                return;
            }
        }
    });
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => {
                // Something it left running may go on printing, so this stops in time too.
                let mut printed = Vec::new();
                while started.elapsed() < WAIT
                    && let Ok(chunk) = chunks.recv_timeout(Duration::from_millis(300))
                {
                    printed.extend(chunk);
                }
                return Some(printed);
            }
            Ok(None) if started.elapsed() < WAIT => thread::sleep(Duration::from_millis(100)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_records_windows_count_and_one_that_started_again_is_empty() {
        let now = Local::now().timestamp();
        let window = |minutes, used, resets, seen| Window { minutes, used, resets, seen };
        let windows = [
            window(10_079, 5.0, now + 60, 1),
            window(240, 9.0, now + 60, 1),
            window(299, 10.0, now - 1, 3),
            window(10_080, 7.0, now + 60, 3),
        ];
        let plan = recorded(Agent::Codex, &windows);
        let limits: Vec<_> = plan
            .limits
            .iter()
            .map(|limit| (limit.name.as_str(), limit.used, limit.resets))
            .collect();
        assert_eq!(limits, [("5-hour", 0.0, None), ("Weekly", 7.0, Some(now + 60))]);
        assert_eq!(plan.checked, Some(3));
    }

    #[test]
    fn an_agent_starts_from_the_answer_kept_last_run() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let file = dir.path().join("limits.json");
        let homes = Homes {
            claude: dir.path().join("projects"),
            codex: dir.path().join("codex"),
            antigravity: dir.path().join("none"),
        };
        let unrecorded = |_| anyhow::bail!("not recorded");
        let plan = |asker: &Asker, ask| asker.plans(&homes, &[Agent::Antigravity], ask, unrecorded);
        assert_eq!(plan(&Asker::keeping(file.clone()), true)?[0].limits, []);
        let limit = Limit { name: "Weekly · Gemini".into(), used: 25.0, resets: None };
        let kept = Plan { agent: Agent::Antigravity, limits: vec![limit], checked: Some(1) };
        fs::write(&file, serde_json::to_vec(&[&kept])?)?;
        assert_eq!(plan(&Asker::keeping(file), false)?, [kept]);
        Ok(())
    }
}
