# Hosts

A host is reached with the person's own `ssh`, or `NOEMA_DECK_SSH` in tests, and nothing is installed on it. [Design › Hosts](../design/hosts.md) says what a person sees.

## Which hosts

`~/.ssh/config` and the files it includes, to four deep, are read at each snapshot: every `Host` pattern without `*`, `?` or `!` is a host, shown with its block's `HostName`, `User` and `Port`. `Match` blocks are passed over. Deck gives `ssh` the alias and lets it resolve the rest.

Hosts added in Deck are kept in the store with an address and a port. For a host of the config the store keeps a folder, whether a password is kept, and whether the person hid it; the snapshot holds hidden hosts too, marked, so Settings can show them again. A name that is not a host is taken as an address, so one can be reached before it is kept. A name or an address `ssh` would read as an option is refused, and the address comes after `--`.

## One connection

Every `ssh` Deck runs for a host carries `ControlMaster=auto`, `ControlPath=~/.ssh/deck-%C` and `ControlPersist=600`, so the first opens a connection the others share and that stays ten minutes after its last use, with `ServerAliveInterval=30`. The sockets lie in `~/.ssh`, which only the person can open, and whose path is short enough for a socket's name. `ssh -O check` tells whether a host's connection is open.

## In a pane

A shell is `ssh -t`, given a command only when it starts in a folder. An agent is `ssh -t` with a command. Either command is one word, `exec sh -c '…' deck <folder> …`, so whatever shell the person uses there reads only quoted words, and the script is `sh`'s: it changes folder, where a leading `~` is the home there, and becomes the person's own shell, as a login shell, and for an agent an interactive one, so the agent is found as it is in a terminal there. The pane is kept with its host and reopened by connecting again.

A chat on a host is driven as [Chat › On a host](chat.md#on-a-host) tells.

## In the background

A script is given to the host's `sh` on its input, with `BatchMode=yes` and eight seconds to connect, so it never asks the person for anything. A host that wants a new key accepted, or a password Deck does not keep, answers with an error that says to open a terminal on it first; once that terminal's connection is open, the background shares it. The answer is taken when `ssh` exits, not when its pipes close, as the connection it leaves open may hold them.

## Passwords

`host/secret.rs` keeps a host's password in the macOS Keychain, under the service `Noema Deck SSH` and the host's name, through `/usr/bin/security`, or `NOEMA_DECK_SECURITY` in tests. The command that adds it is written to the tool's input, as a command's arguments are open to every program, and the password goes as hex, which the tool gives back as written; given a password with other letters, it answers in hex of its own. The store keeps only that there is one, and the interface is told no more.

For such a host `ssh` runs with `NumberOfPasswordPrompts=1`, `SSH_ASKPASS` set to Deck's own program and `SSH_ASKPASS_REQUIRE=force`, so it asks Deck, started again with the host's name in `NOEMA_DECK_ASKED`, and that answers from the Keychain only a question that ends in `password:`. Whether to trust a new host, or a key's passphrase, gets no answer, which `ssh` takes as a no.

Before a pane opens on the host, the core opens the shared connection this way, so the pane's own `ssh` finds it open and asks nothing; when that fails, the pane's `ssh` asks as before. A password the host refuses is offered to it no more until it is changed, as a host may shut out an address after a few wrong ones and the monitor asks every two seconds.

## Sessions

Deck cannot read a host's records as it reads this machine's, so it starts there only Claude Code, with `--session-id`, and keeps the session's host, folder, title and last use in the store, beside the sessions of agents named in Settings, under the setting's old name, `remote_sessions`. The map lists these beside the agents' own, and lets one go when it leaves its last domain. Opening one runs `claude --resume` on its host. When its pane opens and when it closes, a script reads the `custom-title` and `ai-title` records of its transcript there, and Deck takes that title unless the person named the session in Deck.

## Readings

The `monitor` route takes a host. One script prints the host's counters, each part under a line that names it:

- on Linux `/proc/stat`, `loadavg`, `meminfo`, `net/dev`, `diskstats` and every process's `stat`, with `df`, `ps` for the users and `nvidia-smi` when there is one;
- on macOS `sysctl`, `vm_stat`, `netstat -ib`, `ioreg`, `df` and `ps`.

The core keeps the last reading of each host and answers with the same `Sample` as for [this machine](monitor.md): rates are what moved between two readings, a processor's share is its time not idle, and a process's share is the processor time it gained. Memory in use on Linux is the total less what the kernel calls available. Interfaces a container or a bridge makes, a drive's partitions and loop devices are left out. macOS keeps no count of each processor's time, so a Mac's processors are as busy as its processes together. The first reading, and one more than ten seconds after the last, is taken twice half a second apart.

The Linux part was checked against text written to the formats of `/proc`, and the macOS part by running the script on the machine this was written on. Neither was read from a real host over a real connection.
