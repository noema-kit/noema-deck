# Search

The `search` route takes a phrase and answers with the sessions in which it was said: each one's key, how often, and the first place, as the text before it, the phrase as written, and the text after. [Design › Sessions](../design/sessions.md) says what a person sees.

| Agent | Text read |
| --- | --- |
| Claude Code | `user` and `assistant` records of a session's transcript: a message that is a string, and the `text` blocks of one in blocks. Records marked `isMeta`, tools' results, reasoning and sub-agents' transcripts are left out |
| Codex | `user` and `assistant` messages of a rollout a person can resume, without the context and instructions Codex sends as the person's |
| Antigravity | The content of `USER_INPUT` and `PLANNER_RESPONSE` steps |

- **Kept in memory.** What was said is a small part of a record: 25 MB of 2.3 GB on the machine this was written on. It is read when a search box is first entered, in a little over a second there, and a file is read again only when it changes. Nothing is written to disk.
- **Matching.** A phrase matches as typed, with the letters A to Z in either case. One Aho-Corasick automaton is built for each search and runs over all the text: on 1.9 GB of records a search took 17 to 21 ms, where trying the phrase at every byte took about 30. Two characters are the fewest looked for.
- **Lines.** Codex writes a record's kind first, so only the head of a line is looked at to tell a message from megabytes of a tool's output.
- **In the interface**, a title matches at once and what was said follows when typing pauses, so the list never waits for the core.

Antigravity's steps were read from conversations that held no reply, so the field its answers lie in is taken to be the one its prompts use.
