# Terminal

The terminal view runs sessions and shells in tabbed panes. [Architecture › Panes](../architecture/panes.md) and [Terminal](../architecture/terminal.md) say how it is built.

## Tabs and groups

- **Tabs.** A pane runs an agent on a session, or the login shell, and is a tab in a group. A tab carries its agent's logo with the session's [state](sessions.md#state) in its corner, comes forward at a press, closes by its button or a middle click, and is renamed by a double click. A right click on a tab opens its session's menu, and the list's row shows a session on the map. A new session or shell opens as a tab beside the one in front, where that one works now. ⇧⌘] and ⇧⌘[, or ⌃⇥ and ⌃⇧⇥, go through a group's tabs, and ⌘1 to ⌘9 pick one.
- **The strip.** Each group has a strip: its tabs, a button for one more, whose menu, headed by the folder its tab in front works in, starts a shell or a new session of each agent there at a click, the session in that tab's domain, or opens New session with that folder for the rest; then the tools of the tab in front, its chat and terminal switch and Run again. The window's own tools stand once, at the right of the strip at the top right, as in Claude's desktop app: Changes, Files and Web for the active pane, and the splits of its group. A tab is as wide as its name, up to a limit, and as wide in front as behind, so nothing shifts when another comes forward. A strip too narrow for everything keeps its tabs: the splits go first, then the other buttons, then the tabs behind give way, the longer names more, down to their logos, while the one in front keeps its name; then the row scrolls, with the one in front kept in sight and the button for one more beside it.
- **Agents typed in a shell.** Typing `claude`, `codex` or `agy` at a shell's prompt makes the tab the session's: it takes the agent's logo and colours and, once Deck finds the session, also one picked in the agent's own list, its name, its row in the list and the switch to its [chat](chat.md#faces). **Continue here** in the chat stops the agent in the shell, which waits beneath the chat. When the agent ends, as by ⌃C, the tab is the shell's again. A run without its interface, such as `claude -p` or `codex exec`, leaves the tab as it is.
- **Groups** tile in rows and columns. ⌃⌘V and ⌃⌘H split the active one with a shell, side by side or one above the other, as Vim's vertical and horizontal splits. ⌥⌘ and an arrow move to the group that way, and ⌘] and ⌘[ to the next and previous.
- **Carrying.** Drag a session from the list, or a tab, into the terminal. On a strip it goes between the tabs there; in the middle of a pane it joins that group's tabs; near a pane's edge it splits the group.
- **Closing.** A tab closes when its process exits, and its group with its last tab. One that fails within two seconds stays open, so its output can be read.
- **Background.** **Run in background** in a shell's menu, or ⌥⌘W, takes its tab away and leaves it running, as a server it started, also after Deck quits, until it ends or is closed. The open list keeps it, its icon in the theme's colour for the background; a click there gives it a tab again, and it then stops with Deck as any other. A shell still running that Deck lost track of comes back here when Deck starts.
- **Resizing.** When a pane changes size, as the list shows or hides, its lines wrap again and an agent draws again; you stay on the line you were reading, and the pane shows the new drawing at once.

## Keys and links

- **As in a Mac terminal**, ⌘← and ⌘→ go to the line's ends, ⌥← and ⌥→ a word along, ⌘⌫ deletes the line, ⇧⏎ breaks a line in an agent's prompt, an agent that asks hears ⌥⏎ and ⌃⏎ as themselves too, ⌘K clears the pane, ⇧⌘F finds text in it and ⌥-drag selects even when a program has the mouse. Files dropped on a pane come as their paths.
- **Links.** ⌘-click opens a web address in the browser, and a file a pane names in the [side panel](side-panel.md), at the line it gives, as `src/main.rs:12`; a folder shows there as a tree. ⌥⌘-click opens either in its own app instead.

## Colours

- **Palette.** Panes take the theme's sixteen-colour palette for the mode in view. A shell shows the colours you chose, a prompt's among them, exactly. On a light ground, an agent's own colours beyond those sixteen keep their hue at less strength, and its pale plates sit as faint as the chat's code, so its blues and greens come to the theme's quiet tone; its text too faint to read is darkened, as VS Code does. On a dark ground, agents' colours show exactly too. Noema's light palette keeps every hue readable on its page as it is, with pale greys for what programs set behind text.
- **Light and dark.** Programs that ask, such as Neovim, are told when Deck turns light or dark. Claude Code and Antigravity start with the light or dark theme that matches and keep it. After a change they go on working, and Deck turns their colours over: each keeps its hue and takes the lightness opposite its own, in what they have drawn and in what they draw next, and gets its own back when the mode returns. A ground turns more gently than text, so the plate behind code stays as faint on a light page as on a dark one, as the chat draws code. Their pane keeps a button that reopens the session in the agent's own colours for the mode.

## Environment and fonts

- **Environment.** A pane gets the login shell's environment, a UTF-8 locale if the profile sets none, and `TERM_PROGRAM=NoemaDeck`. It drops the variables of the terminal Deck was started from, which would make programs speak that terminal's dialect.
- **Fonts.** Deck bundles no typeface. A prompt that draws icons needs a font that has them, such as a Nerd Font; the font menu marks these.
