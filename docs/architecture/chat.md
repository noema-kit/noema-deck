# Chat

The `chat` route reads a session's record as the rows of a chat: Claude Code's transcript, here or on its host, Codex's rollout or Antigravity's transcript. The page knows no agent: each speaks through a `Driver` in the core, which reads what the agent prints into events and writes what the person does as the agent's own lines. [Design › Chat](../design/chat.md) says what a person sees.

## Events

An agent's record, and what it says when it runs without a terminal, are read into a few events, in `chat::event`.

- An `Item` is a row under an ID, which a later telling of the same ID replaces. It is one of:
  - what was said;
  - a thought;
  - a step, which is a tool call with its kind, title, state, time, input, output, path, an edit's hunks, a sub-agent's own record and how many pictures it answered with, which `picture` reads from the record under the step's ID as it does a message's (Claude Code's records only);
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

### Codex

Codex's rollout keeps each item of a turn once it has ended, as an `item_completed` event spelled as Codex spells its own types, and its app server, `codex app-server`, sends the same items begun and ended under the same IDs, spelled in camel case, so `agent::codex::chat` reads both, and a test holds one real turn kept both ways to the same rows.

A command that only reads a file is a reading of it and one that only searches a search, as Codex parses them; the shell that ran a command is left out of what shows. An edit of several files is a step for each. A thought Codex kept no words of has no row, and none has a length, as Codex writes a thought only once it is over. Rollouts from before Codex wrote items show what was said without the steps.

### Antigravity

`agy` keeps each conversation's steps one to a line in `brain/<id>/.system_generated/logs/transcript_full.jsonl`, which `agent::antigravity::chat` reads:

- what `<USER_REQUEST>` holds is what the person said;
- a `PLANNER_RESPONSE` holds the agent's thought, its words and its tool calls;
- each `GENERIC` step answers the oldest call unanswered, as none names its call, headed with when it began and ended, which give its length, and a command's exit code;
- an `ERROR_MESSAGE` is a note;
- `update_steps` is the task list.

A test holds the transcript of the turn kept over ACP. As it runs, `agy acp` tells rows under IDs of its own, so the page reads the transcript only while the agent does not run, and a keeper found again tells the agent's state without its rows, which the transcript has.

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
- **Filled near the reader.** A reply more than twelve rows from the end is drawn empty, at a guessed height, and filled in once it comes within a screen of the view. WebKit styles every element of a chat again whenever its pane shows, and replies hold nearly all of them: on a session of 315 rows the chat held 2,700 elements rather than 22,800, and bringing its tab forward took about 65 ms rather than 100. A reply made again may be in sight, so it is filled in at once.
- **Streaming.** While the agent streams, a draw waits until the page has rested four times as long as the last draw took, and at least a twentieth of a second, so the page stays free to use however long a reply grows. The reply being written is one node that no draw makes again: its text comes out by the time gone, not the frames drawn, a tenth of what waits each 15 ms and at least 300 characters a second; each block is drawn once it has ended, after a blank line outside a fenced block, and only the one still growing is drawn again; it colours no code and draws no diagram until its turn ends and all of it is out, when it is drawn whole.
- **What was sent** shows as a row of the page's own until the agent's row for it comes, matched by its words. When the agent ends, the page lets go of every row and reads the record again, which then tells it all. A chat that found no record when it opened, a new session's or a fork's, looks for it while the agent runs.
- **Beside the rows.** The task list, background work and word of a limit stand on the composer, not among the rows, and a sub-agent's steps are drawn under the step that handed it the work, read from its own record when it ran elsewhere.
- **Run.** Shell blocks in replies have Run, which reuses a shell only where the core's `waits` finds it at its prompt, its process leading the group in front on its terminal, in the session's folder, both resolved through links.
- **Line notes.** Changes keeps each line note with its repository and gathers those on the one it shows into one message for the active session's chat.
- **The composer.** `compose.ts` is the composer: the lists a `/` and an `@` open, the latter ranked as Files' filter ranks names, the pictures attached, and a menu for each setting the agent told. It keeps each agent's commands and the settings it started with in the page's storage, so a chat lists and names them before its agent has told them; a setting chosen then is asked of the agent once it tells its own, and a `/` typed before the commands came lists them when they come. The box takes its height again whenever its width changes, as one measured out of sight is wrong. What is typed while the agent works waits in the page and is sent when a `Turn` comes.
- **Following.** What is unfolded is remembered by ID outside the rows. The view follows the end only as a chat opens or is read again, and after the end button, until the reader leaves it by the wheel, a key, the scroll bar or sending, and not by where it happens to be, since rows take their real height only as they come into sight. What is sent is held at the top of the view by giving the column a least height that leaves room beneath it, kept as the view changes size.

## Driving

Each agent's driver runs it under a keeper [on pipes](panes.md#on-pipes).

### Claude Code

`open` with `chat` runs `claude -p` on `stream-json` both ways, with `--include-partial-messages`, `--replay-user-messages` and `--permission-prompt-tool stdio`, under a keeper on pipes, and greets it with `initialize`, as Anthropic's SDK does. Such a pane's `read` answers events where a terminal's answers text.

`send` writes a `user` line, `interrupt` the request of that name, and `answer` the reply to a `can_use_tool` request: allow with the input the request held, with the agent's own suggestions to allow from now on, deny with a message, or the answers under each question's text. Each request is kept by its ID until it is answered, its call has a result or the turn ends, so one answered before Deck quit is not asked again of a keeper found again; any other request the agent makes, such as an MCP server's form, is refused at once, so it never waits on Deck. A picture goes as an `image` block beside the text.

`start` with `chat` starts a new session so, and with `fork` as a fork of another, resumed with `--fork-session` up to the agent's last message before the row.

Claude Code is started with `CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING`, so it keeps each file as it was before each message, as its own interface does: `restore` asks `rewind_files` first as a dry run, which alone names the files, then for real, and tells how that went as a note. It is asked `get_context_usage` after its greeting and each turn. `background_tasks_changed` tells its background work whole, and `halt` is `stop_task`. A `rate_limit_event` whose status changed from allowed makes a note.

A keeper named and gone is not replaced: a chat's agent starts when something is typed. The pane read that first learns a new session's ID also hands it to the tab.

### What Claude Code runs with

After `initialize`, whose answer lists its models, its commands and its mode, the agent is asked `get_settings` for the model and effort in use, again after each turn, which a command may have changed, and again when its keeper is found, as its first answers may be long gone from what the keeper kept. A model is told by the name it is offered under, `default` left out where it is one of the others, and effort offers the levels of the model in use.

`set` writes `set_model`, `set_permission_mode` or `apply_flag_settings` with `effortLevel`, under a request ID that names the change, and the setting is told again when the agent answers that it made it; `system` frames tell the mode whoever changed it. Anthropic's Python SDK names `set_model` and `set_permission_mode`. `get_settings` and `apply_flag_settings` were only seen to work in 2.1.333, and an agent that refuses one leaves that setting as it was.

### Codex

`open` with `chat` runs `codex app-server`, one to a chat, and greets it with `initialize`, then `thread/resume` for the session or `thread/start` in the folder, `model/list` and `skills/list`, all at once; what is sent before the thread is ready waits for it. A thread that cannot be opened drops what waited and ends a turn with Codex's words as a note, and each send after ends so at once, as `send` answers with events of its own. A server found again is asked only for its models and skills. A new thread's ID comes back at once, and the map takes it for the session it started, so the session is known by it before Codex lists it.

`send` starts a turn with `turn/start`, or joins the one running with `turn/steer`; `/compact` and `/review` are requests of their own, and a skill named after a `/` goes as one. `interrupt` is `turn/interrupt`.

Asks are the server's requests for leave to run a command, to change files and for answers to questions: Allow is `accept`, the agent's proposal `acceptWithExecpolicyAmendment` or `acceptForSession`, and Deny `decline` with what was typed sent after it, or `cancel` where decline is not offered. A request Deck does not answer is refused at once, so the agent never waits on it.

Codex takes the model, the effort and the mode with the next turn, so `set` answers with the settings at once. The modes are Codex's own four, each a policy for asking, a sandbox and who reviews:

- read only, which asks before anything else;
- default, which works in its folder;
- auto, which Codex calls Approve for me and which has a reviewer agent answer what it asks;
- and full access.

A thread is opened in auto, as every session Deck opens runs in Auto mode.

A step still running when its turn ends was cut short, as Codex does not end an item it was stopped in. `thread/tokenUsage/updated` tells how full the context is, `turn/plan/updated` the task list, and an `error` it gives up on a note in its words. A fork is `thread/fork` with the last turn it keeps, and runs its first turn with the parent's model and effort.

### Over ACP

Antigravity, as `agy acp`, and the [agents named in Settings](agents.md#agents-named-in-settings) speak ACP. `agent::acp::chat` speaks the [Agent Client Protocol](https://agentclientprotocol.com), version 1: `initialize` with no files and no terminal offered, then `session/new`, `session/resume` where Deck reads the record, or `session/load`, which replays the session, where it cannot.

`session/update` is read into rows:

- message and thought chunks begin a row and add to it until something else is told, or until the agent names another message by `messageId`;
- `tool_call` and `tool_call_update` make a step whole, its kind from ACP's, its edit's hunks from the text before and after, which agy gives whole;
- `plan` is the task list, `usage_update` how full the context is, `available_commands_update` the commands.

The person's own message is told by the driver, as an agent does not repeat it.

`session/request_permission` is an ask: Allow picks the option the agent marks `allow_once`, its `allow_always` one is offered under its own name, and Deny `reject_once`, with what was typed sent after the turn. Settings are the agent's `configOptions` where it offers them, set by `session/set_config_option`, else its modes and models. Antigravity is set to its `auto` mode as its session opens, before anything waiting is sent.

A session that cannot be opened ends a turn with the agent's words as a note, as does each prompt after, at once; an agent found again is asked nothing, as a load would replay the session. A prompt sent while one runs waits for its answer, which ends the turn and sends what waited: `cancelled` is a stop, `refusal`, the two limits and an error a note, and an `end_turn` with nothing told a note that says so, as OpenCode 1.14 ended turns its model refused without a word. `interrupt` answers what was asked with `cancelled` and sends `session/cancel`. Any other request of the agent's is refused at once.

## On a host

A Claude Code chat there is `ssh -T` with the same command line as a terminal's, behind `env CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING=true`, under a keeper on pipes. Its record is found with one script, `wc -c` and its path under `projects`, and a stretch is `tail -c +N | head -c M`, read as bytes through the shared connection, so a first reading or a follow costs one or two `ssh` calls that open nothing.

`Stretches`, in `chat::record`, is what a reading needs of a record, here or there; a test reads one record both ways to the same rows. Pictures, sub-agents' own records and forks are read on this Mac only, and such a chat is lent none of this Mac's files: no `@` list, file links or Changes. [Hosts](hosts.md) tells how Deck reaches one.

## A tab's face

The chat sits in the session's pane beside its terminal, and the pane's face answers for whichever shows. The pane has one process, the terminal's program or the chat's, and lets one go before the other starts; what followed the first sees that the process is no longer the pane's. A chat's turns and asks mark the tab through the same reports a terminal's program sends.

`open_panes` keeps `chat` with a session's tab, `driven` when its keeper runs the chat's agent, and `draft`, what was typed and not sent; one kept without a keeper starts its agent again only as a chat that shows would. The face sessions open with is kept with the window's layout, not in the store.
