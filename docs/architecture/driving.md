# Driving

A chat that runs its agent speaks to it through the agent's `Driver` in the core, which reads what the agent prints into the [events](chat.md#events) a record is read into, and writes what the person does as the agent's own lines. Each driver runs its agent under a keeper [on pipes](panes.md#on-pipes). [Chat](chat.md) tells how a record is read and drawn, and [Design › Chat](../design/chat.md) what a person sees.

## Claude Code

`open` with `chat` runs `claude -p` on `stream-json` both ways, with `--include-partial-messages`, `--replay-user-messages` and `--permission-prompt-tool stdio`, under a keeper on pipes, and greets it with `initialize`, as Anthropic's SDK does. Such a pane's `read` answers events where a terminal's answers text.

`send` writes a `user` line, `interrupt` the request of that name, and `answer` the reply to a `can_use_tool` request: allow with the input the request held, with the agent's own suggestions to allow from now on, deny with a message, or the answers under each question's text. Each request is kept by its ID until it is answered, its call has a result or the turn ends, so one answered before Deck quit is not asked again of a keeper found again; any other request the agent makes, such as an MCP server's form, is refused at once, so it never waits on Deck. A picture goes as an `image` block beside the text.

`start` with `chat` starts a new session so, and with `fork` as a fork of another, resumed with `--fork-session` up to the agent's last message before the row.

Claude Code is started with `CLAUDE_CODE_ENABLE_TODO_TOOLS`, without which 2.1.337 offers neither `TodoWrite` nor the task tools that replace it, so its task list shows. It is also started with `CLAUDE_CODE_ENABLE_SDK_FILE_CHECKPOINTING`, so it keeps each file as it was before each message, as its own interface does: `restore` asks `rewind_files` first as a dry run, which alone names the files, then for real, and tells how that went as a note. It is asked `get_context_usage` after its greeting and each turn. `background_tasks_changed` tells its background work whole, and `halt` is `stop_task`. A `rate_limit_event` whose status changed from allowed makes a note.

A keeper named and gone is not replaced: a chat's agent starts when something is typed. The pane read that first learns a new session's ID also hands it to the tab.

## What Claude Code runs with

After `initialize`, whose answer lists its models, its commands and its mode, the agent is asked `get_settings` for the model and effort in use, again after each turn, which a command may have changed, and again when its keeper is found, as its first answers may be long gone from what the keeper kept. A model is told by the name it is offered under, `default` left out where it is one of the others, and effort offers the levels of the model in use.

`set` writes `set_permission_mode` at once, as the mode decides what is asked leave for. The model and effort wait for the next message that starts a turn, as in Claude's desktop app: Claude Code 2.1.335 applies `set_model` at once and notes the switch in the conversation, so a switch written during a turn changed the model midway, and a turn was seen to hang after one. That message first writes `set_model` and `apply_flag_settings` with `effortLevel`, each under a request ID that names the change, and goes once they are answered, so the whole turn runs with them. What is sent behind it waits with it, a message sent into a running turn leaves the changes for the next, and a stop sends what waits first, so its turn is the one that stops. `set` tells the choice at once and the agent's answer tells it again; a refusal is a note with the agent's words, and the setting goes back to what runs. `system` frames tell the mode whoever changed it. Anthropic's Python SDK names `set_model` and `set_permission_mode`. `get_settings` and `apply_flag_settings` were only seen to work in 2.1.333.

## Codex

`open` with `chat` runs `codex app-server`, one to a chat, and greets it with `initialize`, then `thread/resume` for the session or `thread/start` in the folder, `model/list` and `skills/list`, all at once; what is sent before the thread is ready waits for it. A thread that cannot be opened drops what waited and ends a turn with Codex's words as a note, and each send after ends so at once, as `send` answers with events of its own. A server found again is asked only for its models and skills. A new thread's ID comes back at once, and the map takes it for the session it started, so the session is known by it before Codex lists it.

`send` starts a turn with `turn/start`, or joins the one running with `turn/steer`; `/compact` and `/review` are requests of their own, and a skill named after a `/` goes as one. `interrupt` is `turn/interrupt`.

Asks are the server's requests for leave to run a command, to change files and for answers to questions: Allow is `accept`, the agent's proposal `acceptWithExecpolicyAmendment` or `acceptForSession`, and Deny `decline` with what was typed sent after it, or `cancel` where decline is not offered. A request Deck does not answer is refused at once, so the agent never waits on it.

Codex takes the model, the effort and the mode with the next turn, so `set` answers with the settings at once. The modes are Codex's own four, each a policy for asking, a sandbox and who reviews:

- read only, which asks before anything else;
- default, which works in its folder;
- auto, which Codex calls Approve for me and which has a reviewer agent answer what it asks;
- and full access.

A thread is opened in auto, as every session Deck opens runs in Auto mode.

Plan is a fifth mode, a collaboration mode beside the policy, kept with the mode before it: Codex talks the plan through and asks its questions, `request_user_input`, only there. `turn/start` takes it as `collaborationMode` with the model and effort, which needs `experimentalApi` declared in `initialize`, and the first turn after another mode is chosen takes `default`. A thread resumed in Plan opens in it. A question's answer is sent by each question's ID, and its step told at once, as the server tells no item for it.

A step still running when its turn ends was cut short, as Codex does not end an item it was stopped in. `thread/tokenUsage/updated` tells how full the context is, `turn/plan/updated` the task list, and an `error` it gives up on a note in its words. A fork is `thread/fork` with the last turn it keeps, and runs its first turn with the parent's model and effort.

## Over ACP

Antigravity, as `agy acp`, and the [agents named in Settings](agents.md#agents-named-in-settings) speak ACP. `agent::acp::chat` speaks the [Agent Client Protocol](https://agentclientprotocol.com), version 1: `initialize` with no files and no terminal offered, and forms as the one kind of elicitation taken, then `session/new`, `session/resume` where Deck reads the record, or `session/load`, which replays the session, where it cannot.

`session/update` is read into rows:

- message and thought chunks begin a row and add to it until something else is told, or until the agent names another message by `messageId`;
- `tool_call` and `tool_call_update` make a step whole, its kind from ACP's, its edit's hunks from the text before and after, which agy gives whole;
- `plan` is the task list, `usage_update` how full the context is, `available_commands_update` the commands.

The person's own message is told by the driver, as an agent does not repeat it.

`session/request_permission` is an ask: Allow picks the option the agent marks `allow_once`, its `allow_always` one is offered under its own name, and Deny `reject_once`, with what was typed sent after the turn. Settings are the agent's `configOptions` where it offers them, set by `session/set_config_option`, else its modes and models. Antigravity is set to its `auto` mode as its session opens, before anything waiting is sent.

`elicitation/create` in form mode is an ask of questions, one for each field of its `requestedSchema`, in the order the schema requires them; a field is asked by its title, else by the request's own message where it is the only one, and its choices are the schema's `enum` values, its `oneOf` titles, or Yes and No. A field to write in beside one with choices, named as it with `_other`, as agy asks `q1` and `q1_other`, is that question's own answer, and a field to write in alone is a question answered in words. What is chosen answers `accept` with each field under its own name, a list where the field takes several, and what was written under its field to write in; the step that asked is told answered at once. A URL is declined at once, as is an answer written where no field takes words, which goes to the agent as a message instead; a stop cancels what was asked.

A session that cannot be opened ends a turn with the agent's words as a note, as does each prompt after, at once; an agent found again is asked nothing, as a load would replay the session. A prompt sent while one runs waits for its answer, which ends the turn and sends what waited: `cancelled` is a stop, `refusal`, the two limits and an error a note, and an `end_turn` with nothing told a note that says so, as OpenCode 1.14 ended turns its model refused without a word. `interrupt` answers what was asked with `cancelled` and sends `session/cancel`. Any other request of the agent's is refused at once.
