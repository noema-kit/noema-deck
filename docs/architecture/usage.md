# Usage

The `usage` route answers with a `Report`: tokens by day, agent and model, and tokens by session and day. The interface picks the span and the agent itself, so changing either sends no request. The `limits` route answers with each agent's `Plan`, or one agent's: each window's name, the share used and when it starts again. [Design › Settings](../design/settings.md#usage) says what a person sees.

## Tokens

| Agent | Records read | Counted |
| --- | --- | --- |
| Claude Code | Every transcript under `projects`, sub-agents' in the session's folder included | `message.usage` of each `assistant` record, once per `message.id`: the finished part, else the one with the most output |
| Codex | Rollouts in `sessions` and `archived_sessions`, compressed or not | `last_token_usage` of each `token_count` event whose running total moved, once per time and total. Its cached input is taken out of input. The latest `rate_limits` give the plan limits |
| Antigravity | `brain/<id>/.system_generated/logs/transcript_full.jsonl` of the CLI and of the editor beside it | The tokens of each finished `PLANNER_RESPONSE` step. Its model is the step's own, else the last `Model Selection` chosen |

Tokens come in four kinds: fresh input, input read from the prompt cache, input written to it, and output, reasoning included. A file is read again only when its time or length changes, on as many threads as there are cores: Codex compresses old rollouts, and in a release build the first reading of 2.3 GB of them took 1.8 seconds, against 7 on one thread. Only lines that can hold tokens are parsed, and a line's head is searched for all its marks in one pass: on 1.9 GB, the command-line `usage` went from 0.82 to 0.53 seconds, most of the rest unpacking Codex's compressed rollouts.

Replies are added up by local date, which is found once for each quarter hour they fall in: every offset from UTC in use, and every change of one, falls on a quarter hour. A reading in which none of the 2,100 files changed takes about 31 ms, against 51 when each reply's date was found and written out alone.

Claude Code's and Codex's records were read from the versions [Agents](agents.md) names. Antigravity's token fields follow cc-switch's reader, as no conversation on the machine they were tested on had any.

## Plan limits

| Agent | Plan limits |
| --- | --- |
| Claude Code | `claude -p /usage`, with no tools, settings or saved session, answered by Claude Code itself without a model. It keeps the answer in `.claude.json` as `cachedUsageUtilization`, whose `limits` Deck reads when it is for the account signed in |
| Codex | `rate_limits` of the latest `token_count` event. A window whose reset has passed was not used since |
| Antigravity | `agy --print /usage --output-format json`: each model group's `5h` and `weekly` buckets, with the share remaining |

Claude Code and Antigravity are asked at most every two minutes and given 45 seconds, each in the login shell's environment, as a pane is: cut off from the proxy the shell sets, `agy` took 31 seconds to answer rather than 5. `agy` leaves a process behind that holds its output open, so what it printed is taken as it comes, not at the end of the pipe. An agent being asked never holds up reading what is already known.

## Figures at hand

So the pages open on figures at hand:

- **At start**, Deck reads the agents' records and asks both agents in the background. A later reading rereads only the files that changed, in a few hundredths of a second.
- **Antigravity's last answer** is kept in `limits.json` beside the [store](store.md), as `agy` keeps none. Claude Code keeps its own.
- **Each card** asks its own agent, and takes the answer as it comes, showing the last one until then.
- **A chat's usage ring** shows what is known as the chat opens, and asks its agent again when that is older than ten minutes, after a turn when older than five, and as its menu opens when older than two. It binds the model to its limit with `binding` in `chat/compose.ts`.
- **The desktop window** runs every command on the runtime's threads for blocking work. On its few workers, a handful of panes waiting up to twenty seconds for output would leave every other request in line.
