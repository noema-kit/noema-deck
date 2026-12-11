# Store

One SQLite file in the per-user application data directory, beside `limits.json`, which keeps Antigravity's last [plan limits](usage.md#plan-limits). Nothing from a session's content is stored.

What earlier versions kept carries over, as these keep the earlier name, Noema Deck: the folder `noema-deck`, the file `deck.db`, the app identifier `kit.noema.deck`, the Keychain service `Noema Deck SSH` and the interface's `noema-deck-` keys in local storage.

| Table | Columns |
| --- | --- |
| `domain` | `id`, `name`, `x`, `y` |
| `link` | `parent`, `child` |
| `assignment` | `domain`, `agent`, `session` |
| `setting` | `name`, `value` |

The `setting` table keeps:

- the last folder;
- the panes to reopen with their keepers and layout tree;
- the appearance;
- the shortcuts moved to other keys;
- the profile's name and picture;
- the hosts added in ADE;
- the sessions ADE started on hosts, as [Hosts](hosts.md#sessions) tells;
- the agent the last new session started with (`last_agent`);
- and the agents named in Settings (`acp_agents`).

`PRAGMA user_version` counts the upgrade steps a store has had. Opening runs the ones it lacks, and refuses a store from a newer ADE.
