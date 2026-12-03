# Hosts

A host is a machine reached over SSH. Deck runs your own `ssh` for all of it, so your keys, your agent, jump hosts and every option in `~/.ssh/config` apply. Deck keeps no key, and a password only when you give it one. Nothing is installed on a host. [Architecture › Hosts](../architecture/hosts.md) says how it is built.

## Reaching a host

- **Which hosts.** Every host your `ssh` config names, without the patterns that stand for many, and those you add in Settings with a name, an address as `user@machine`, a port and a folder. A host added in Deck is deleted there, and Undo takes that back. One the config names is changed in the config: Deck keeps a folder and a password for it, and hides it from its lists when you ask, until you show it again.
- **In the list.** Each host has a row: a click opens a shell there in a new tab, in its folder, and its mark shows while a connection is open. Its tools show the Monitor for it and a menu, which a right click opens too: a shell, a session, the Monitor, a test, editing, a copy to change, the `ssh` command to copy, disconnecting, and deleting or hiding.
- **Connect in a few keys.** ⇧⌘K opens a palette of the hosts, filtered as you type. An address typed there, as `user@machine`, can be reached without keeping it.
- **One connection.** The first `ssh` to a host opens a connection that the next ones share, and that stays ten minutes after its last use. So a second shell, a reading for the Monitor or a title read in the background starts at once and asks for no password again. A host that wants a new key accepted, or a password Deck does not keep, is first reached in a terminal, where `ssh` can ask.
- **Passwords.** A host's password, given in its form, is kept in the macOS Keychain and nowhere else. Deck gives it to `ssh` when a connection opens, in a pane or in the background, so nothing asks for it. One the host refuses is said so and not offered again until you change it. The form shows that one is kept, never which, and forgets it.

## Shells

A pane on a host shows its host in its tab. A new tab or a split beside it opens on the same host. It comes back when Deck starts again, by connecting again; what ran in it ended with the connection.

## Sessions

New session offers each host. There Deck starts Claude Code, which takes the session ID Deck chooses; Codex and Antigravity choose theirs themselves, and Deck cannot read it on a host yet. Deck keeps the session's host, folder and title itself, so it sits in its domains like any other, opens again with `claude --resume` on its host, and takes the title Claude Code gives it there until you name it in Deck. It leaves Deck when it leaves its last domain; the host keeps it.

## Chats

A Claude Code session on a host runs there as a chat too, over the same connection, and reads as one from its record there, a stretch at a time. Its shell blocks run in a shell on the host. Its `@` lists no files, and its paths and counts are not links, as this Mac's files are not the host's. Pictures, sub-agents' own records and forks stay on this Mac's sessions.

## Not on a host

The side panel shows this machine's files, so a pane on a host has no Files, Changes or Web, and its paths are not links. Search, usage and what a session wrote read this machine's records only. A program on a host stops when its connection drops: nothing there keeps it.

The [Monitor](monitor.md) reads a host too.
