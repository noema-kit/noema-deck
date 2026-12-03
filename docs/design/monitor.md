# Monitor

The third view shows what the machine is doing, as an activity monitor does, and what Deck's own panes cost. With hosts, a menu at its top chooses this Mac or a host, whose readings come over SSH: the same cards and processes, without the panes. A Linux host tells of each processor and of NVIDIA graphics; a Mac reached over SSH tells how busy its processors are together. [Architecture › Monitor](../architecture/monitor.md) says how it is built.

- **Cards.** Processors, with a bar for each one and the load; memory in use, with swap; the graphics processor; bytes received and sent; bytes read and written, with how full each volume is. Each draws the last two minutes, and a point under the pointer says what it was.
- **Motion.** A reading is taken every two seconds, and each line glides one reading behind, so it moves steadily. With reduced motion asked for, a chart is drawn once a reading and stands still between.
- **Panes.** Each open pane with what its processes add up to: the agent or shell it runs, and everything started under it. A row opens its pane.
- **Processes.** The processes of every user, the first twelve or sixty by any column, with a filter by name, owner, number or pane that reaches the rest. One started in a pane is marked with that pane.
- **Idle cost.** The machine is read only while the view shows in a window in sight.

## What the figures mean

Memory in use is what programs hold, what the system keeps for itself and what it has compressed, as Activity Monitor counts it; files kept at hand do not count. A process's memory is its whole footprint, compressed and swapped parts included. macOS tells that only for your own processes, so another user's shows the part in memory now, in lighter ink. A process's share is of one processor, so a busy program can pass 100%. Deck ends no process: closing a pane ends what runs in it.
