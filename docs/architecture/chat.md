# Chat

The `chat` route reads a session's record as the rows of a chat: Claude Code's transcript, here or on its host, Codex's rollout or Antigravity's transcript. The page knows no agent: each speaks through a `Driver` in the core, as [Driving](driving.md) tells. [Design › Chat](../design/chat.md) says what a person sees.

## Events

An agent's record, and what it says when it runs without a terminal, are read into a few events, in `chat::event`.

- An `Item` is a row under an ID, which a later telling of the same ID replaces. It is one of:
  - what was said;
  - a thought;
  - a step, which is a tool call with its kind, title, state, time, input, output, path, an edit's hunks, a sub-agent's own record, the questions it put with what was answered, and how many pictures it answered with, which `picture` reads from the record under the step's ID as it does a message's (Claude Code's records only);
  - a note, in the agent's words where it gives some (a compaction, a stop, a failure, a limit, files put back);
  - or the agent's task list, told whole.
- `More` adds text to a row being written.
- `Ask` is something the agent waits to be answered.
- `Turn` is a turn's end.
- `Facts` is what the agent says of itself: its commands, what a person may change of it, each setting told whole with its choices and the value in use, how full its context is, and what it runs in the background.

Those four come only from an agent as it runs.

## Reading a record

The agents' decoders read their records into these events, and `chat::decode` holds what they and the drivers share. `chat::record` reads a record a stretch at a time and finds its pictures and fork points.

### Claude Code

Claude Code's record and the frames of its structured mode hold the same blocks under the same IDs, so `agent::claude::chat` reads both, and a test holds one real turn kept both ways to the same rows. A command typed is kept as tags that name it, `<command-name>` or a skill's `<command-message>`, with its arguments, and reads as typed. A line's kind is read before the rest of it, since a record holds megabytes that are no message.

A call of `AskUserQuestion` keeps its questions, and its result the answers under each question's text. The task list is built from the calls of `TaskCreate`, `TaskUpdate` and `TaskList`, which Claude Code 2.1.337 offers in place of `TodoWrite`, and from the plan Claude's desktop app keeps with its own tool, `mcp__ccd_turn__update_plan`, whose next-step box, `mcp__ccd_turn__wrap_up`, checks off the task in hand and stays a step the page draws as the box; a created task takes the ID its result gives, and a listing replaces the list.

### Codex

Codex's rollout keeps each item of a turn once it has ended, as an `item_completed` event spelled as Codex spells its own types, and its app server, `codex app-server`, sends the same items begun and ended under the same IDs, spelled in camel case, so `agent::codex::chat` reads both, and a test holds one real turn kept both ways to the same rows.

A command that only reads a file is a reading of it and one that only searches a search, as Codex parses them; the shell that ran a command is left out of what shows. An edit of several files is a step for each. What a sub-agent of the thread does is a step of its own, named by the agent and what became of it, as is a wait by the clock. A thought Codex kept no words of has no row, and none has a length, as Codex writes a thought only once it is over. Rollouts from before Codex wrote items show what was said without the steps. Codex tells no item for its questions, so a step is made of the `request_user_input` call the rollout keeps, and its output gives the answers by each question's ID.

### Antigravity

`agy` keeps each conversation's steps one to a line in `brain/<id>/.system_generated/logs/transcript_full.jsonl`, which `agent::antigravity::chat` reads:

- what `<USER_REQUEST>` holds is what the person said;
- a `PLANNER_RESPONSE` holds the agent's thought, its words and its tool calls;
- each `GENERIC` step answers the oldest call unanswered, as none names its call, headed with when it began and ended, which give its length, and a command's exit code;
- an `ERROR_MESSAGE` is a note, and a `CHECKPOINT` the note of a compaction, which holds its summary;
- `update_steps` is the task list.

A call of `ask_question` is named by its first question and keeps them all, answered by the next step a line each, `A1: …`; `invoke_subagent` and `send_message` hand work to a sub-agent; and a tool of `agy`'s own or of an MCP server is named by the `toolSummary` the agent writes for the call. A test holds the transcript of the turn kept over ACP. As it runs, `agy acp` tells rows under IDs of its own, so the page reads the transcript only while the agent does not run, and a keeper found again tells the agent's state without its rows, which the transcript has.

### Forks

A Codex thread forked since Codex keeps history in pages holds only what came after the fork; its rollout's first line names the thread it continues and how many bytes of that thread's rollout come before. The map finds those rollouts, a fork of a fork too, and a reading runs through them as one, read whole. A rollout written since Codex's sessions were last listed is found by its name.

`fork_point` finds where a fork from a row holds: for Claude Code the agent's last message before it, for Codex the turn before, with the model and effort the thread last ran with, which a Codex fork does not take by itself.

### Pictures

A row only counts the pictures that came with what was said, as one may be megabytes. `picture` reads one from the record when its row shows, looking from where the chat has read on, and the page draws it from a `data:` address.

### A stretch at a time

A record is read a stretch at a time, here or [on a host](#on-a-host).

A first reading starts at the first turn that begins within a megabyte of the record's end, and looks further back, up to 64 MB, only when none does. `before` reads the stretch that ends at a place an earlier answer gave, and `from` everything since one, or nothing while the record is no longer than it was. The core keeps nothing between readings: a follow reads its turn again from the turn's start, and its rows keep their IDs.

On a 110 MB record a first reading took 6 ms and an unchanged follow 1 ms. A rollout Codex compressed is read whole, about 140 ms in the page for one of 76 MB, and not followed, as Codex compresses only one gone idle.

## The page

The page keeps every row told, in `chat.ts`, and draws them in the record's order, making again only what changed.

- **Rows.** Each row counts how often it was told, and a node is made again only when that count, or what is unfolded, differs. A row made again stands at its old height until it is laid out, so a row in sight never collapses to the height a row out of sight is given. A row read again as it was keeps its node, and what is selected in it; a follow that finds nothing draws nothing, and a sub-agent's rows are found once a draw. On a real session of 308 rows a draw went from about 64 ms to 1 to 4 ms. A row out of sight is not laid out. Turns too short to fill the view bring the ones before them, as no scroll would.
- **Filled near the reader.** A reply more than twelve rows from the end is drawn empty, at a guessed height, and filled in once it comes within a screen of the view. WebKit styles every element of a chat again whenever its pane shows, and replies hold nearly all of them: on a session of 315 rows the chat held 2,700 elements rather than 22,800, and bringing its tab forward took about 65 ms rather than 100. A reply made again may be in sight, so it is filled in at once. The buttons under each prompt and each turn's end wait the same way, which halves the elements a long chat holds again: 3,800 rather than 8,700 on 400 turns of `scripts/perf.sh`. Their bars keep their height while empty, so nothing moves as they fill.
- **Streaming.** While the agent streams, a draw waits until the page has rested four times as long as the last draw took, and at least a twentieth of a second, so the page stays free to use however long a reply grows. The reply being written is one node that no draw makes again: its text comes out by the time gone, not the frames drawn, a tenth of what waits each 15 ms and at least 300 characters a second; each block is drawn once it has ended, after a blank line outside a fenced block, and only the one still growing is drawn again; it colours no code and draws no diagram until its turn ends and all of it is out, when it is drawn whole.
- **What was sent** shows as a row of the page's own until the agent's row for it comes, matched by its words. When the agent ends, the page lets go of every row and reads the record again, which then tells it all. A chat that found no record when it opened, a new session's or a fork's, looks for it while the agent runs.
- **Beside the rows.** The task list told since what was last sent stands at the end of the rows, with how many sub-agents still work under the task in hand; background work, with when each began, and word of a limit stand on the composer. A sub-agent's steps are drawn under the step that handed it the work, read from its own record when it ran elsewhere. A step that asked questions is drawn as them with their answers, and not while it is still asked on the composer.
- **Run.** Shell blocks in replies have Run, which reuses a shell only where the core's `waits` finds it at its prompt, its process leading the group in front on its terminal, in the session's folder, both resolved through links.
- **Line notes.** Changes keeps each line note with its repository and gathers those on the one it shows into one message for the active session's chat.
- **The composer.** `compose.ts` is the composer: the lists a `/` and an `@` open, the latter ranked as Files' filter ranks names, the pictures attached, and a menu for each setting the agent told. It keeps each agent's commands and the settings it started with in the page's storage, so a chat lists and names them before its agent has told them; a setting chosen then is asked of the agent once it tells its own, and a `/` typed before the commands came lists them when they come. The box takes its height again whenever its width changes, as one measured out of sight is wrong. What is typed while the agent works waits in the page and is sent when a `Turn` comes.
- **Following.** What is unfolded is remembered by ID outside the rows. The view follows the end only as a chat opens or is read again, and after the end button, until the reader leaves it by the wheel, a key, the scroll bar or sending, and not by where it happens to be, since rows take their real height only as they come into sight. What is sent is held at the top of the view by giving the column a least height that leaves room beneath it, kept as the view changes size.

## On a host

A Claude Code chat there is `ssh -T` with the same command line as a terminal's, behind `env CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING=true`, under a keeper on pipes. Its record is found with one script, `wc -c` and its path under `projects`, and a stretch is `tail -c +N | head -c M`, read as bytes through the shared connection, so a first reading or a follow costs one or two `ssh` calls that open nothing.

`Stretches`, in `chat::record`, is what a reading needs of a record, here or there; a test reads one record both ways to the same rows. Pictures, sub-agents' own records and forks are read on this Mac only, and such a chat is lent none of this Mac's files: no `@` list, file links or Changes. [Hosts](hosts.md) tells how Deck reaches one.

## A tab's face

The chat sits in the session's pane beside its terminal, and the pane's face answers for whichever shows. The pane has one process, the terminal's program or the chat's, and lets one go before the other starts; what followed the first sees that the process is no longer the pane's. A chat's turns and asks mark the tab through the same reports a terminal's program sends.

`open_panes` keeps `chat` with a session's tab, `driven` when its keeper runs the chat's agent, and `draft`, what was typed and not sent; one kept without a keeper starts its agent again only as a chat that shows would. A keeper found again tells all the agent printed since it started, earlier turns among it, while the record tells its last turn; the page puts each row it did not show yet before the next one it did, so the two keep the record's order whichever comes first. The face sessions open with is kept with the window's layout, not in the store.
