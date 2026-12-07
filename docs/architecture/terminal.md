# Terminal

How the terminal in a [pane](panes.md) fits, scrolls, takes keys and draws. [Design › Terminal](../design/terminal.md) says what a person sees.

## Drawing

Each terminal is xterm.js drawing through WebGL, and through plain elements when WebGL is unavailable. Only the terminals in sight and the last few seen hold a WebGL context, each tens of megabytes of glyphs; one that opens behind its chat takes none until it shows. Its grapheme add-on gives each character the cells agents count for it: two for an emoji, and no more for several signs that draw as one. The page answers a program's question about light and dark (mode 2031) itself.

## Fitting

A terminal takes as many whole rows and columns as fit its pane's body, less its own padding and its scroll bar. The room around the text is therefore the terminal's padding: on the body it would pass for room for text, and the last row and columns would be cut off. What whole rows leave over lies above the text, so the last row sits at the pane's foot, where agents keep their status lines.

A terminal out of sight, behind its chat or another tab, is not fitted: its fit addon reads a box that is not laid out as no room, two columns by one row, and the program would draw for that.

## Resizing

At a new width xterm.js wraps the lines again, and the view moves: as lines join, the rows above the reader go and it slides towards the foot. So before fitting a pane, the page marks the line at the top of the view with an xterm.js marker, which follows it through the wrapping, and notes the first words in view. After fitting, it scrolls back to the mark through the buffer's own scroll, brings the scrollbar into step and draws at once, before the page paints the moved view xterm.js drew while resizing.

What the program then draws again, an agent maybe the whole conversation, stays off the terminal until the program has been quiet for a tenth of a second, or for most of a second, and is written as one frame, without the program's own frame marks (mode 2026), which would end it early. A program that clears its scrollback within two seconds is held again; the clearing takes the mark, so the reader goes back to the row with the same first words nearest where they were. A reader who scrolled meanwhile stays where they went.

## State

A program may tell its terminal what it is doing, by the [Program Status Protocol](https://www.superlogical.com/rex/docs/build/program-status), OSC 7501: idle, working, blocked on a permission, a question or a sign-in, done, or failed. It first asks whether the terminal reads such reports, and reports only once answered, so the page answers, and `status.ts` keeps each pane's reports. Deck writes nothing to an agent's settings for this and never reads the screen to guess.

Claude Code 2.1.332 and Antigravity 1.5.19 were seen to ask and report, and Codex 0.172.0 to report without asking. Codex 0.171.0 sent nothing, and a pane without reports, like a shell's, goes by its output.

## Questions

An agent asks its terminal what it can do, and uses only what is answered. Captured on a pseudoterminal, Claude Code 2.1.332, Codex 0.172.0 and Antigravity 1.5.20 each ask which keys it tells of in full, by the [kitty keyboard protocol](https://sw.kovidgoyal.net/kitty/keyboard-protocol/); Claude Code and Antigravity ask which terminal it is (XTVERSION), and Claude Code asks about drawing a frame at once (mode 2026) only of one that named itself; Antigravity asks whether characters are measured whole (mode 2027). xterm.js 6.0.0 left the keys and the name unanswered, so in a pane each agent kept to what any terminal does.

Panes answer all four: the keys and the frames through xterm.js, the name as `NoemaDeck`, and whole characters as set for good. The name is Deck's own and not xterm.js's: Claude Code treats the wheel of a terminal so named as xterm.js reports it, and a pane reports it line by line, as a native terminal does.

## Wheel

xterm.js sends a program that draws its own screen at most one step per wheel event, however far the wheel turned, and shrinks small turns further, so a long transcript in Claude Code's full-screen interface or in Codex crawled under a trackpad. The page sends instead one mouse report per line the wheel moved, to a program that asked for the mouse, or one arrow key, on the alternate screen. A shell's scrollback stays xterm.js's, and a mouse wheel glides through it.

## Links

⌘-click opens a link in a pane: a web address in the browser, and a file or folder in the side panel, found from where the pane's process works now, so a shell's links follow it as it changes folder. A line and a column after a path, as `src/main.rs:12:5`, or `#L12` after a `file://` address, say where in the file. ⌥⌘-click, and any app or program, goes to the system as before. A `file://` address ends at its query or fragment, such as `#L12-L20`. An app or a program is shown in Finder rather than run, and no other kind of address opens.

Programs mark links with OSC 8, which Claude Code and Antigravity do only when told the terminal shows them, so panes set `FORCE_HYPERLINK=1`; in other text the page finds web addresses, and paths that the core finds a file or folder for. The page takes the click before xterm.js passes it to a program that asked for the mouse.

## Keys

xterm.js sends nothing for ⌘← and ⌘→ and odd sequences for ⌥← and ⌥→, so the page sends what Ghostty and Terminal send: `^A` and `^E`, `ESC b` and `ESC f`, `^U` for ⌘⌫, `^K` for ⌘⌦ and `ESC d` for ⌥⌦. ⇧⏎ sends `^J`, which a shell runs as Return and an agent takes as a line break. A program that asked to be told of keys in full hears ⇧⏎, ⌃⏎ and ⎋ from xterm.js as themselves, and ⌥⏎ from the page, as xterm.js keeps ⌥ on a Mac for the characters it composes.

Keys with ⌘ never reach a program, whatever it asked, so the menu's Copy, Paste and Quit keep working, and ⌘A selects all a pane holds. ⌘K clears a pane on the main screen; a program on the alternate screen keeps what it drew. A shell opened beside a pane asks the core for that pane's working folder. The window takes files dropped from Finder and the page pastes their paths into the pane under them, escaped as Terminal escapes them, which is how Claude Code takes a dropped picture.

## Find

⇧⌘F opens a bar over the pane that finds with xterm.js's search add-on, ignoring case unless the text has a capital. Its marks are decorations, which xterm.js counts as proposed API, in solid colours mixed from the theme's accent and the terminal's ground; the add-on keeps marks it drew for the same text, so a change of colours clears them first.

## Input methods

Under an input method, as when typing Chinese, WebKit hands a character typed with ⇧, such as + or ？, to the page before its key. xterm.js 6.0.0 dropped it, and 6.1 sends it. Other text a key added, xterm.js reads once a timer fires: the character of a key that composes nothing, such as a digit, and the words a composition committed with the sign that ended them. Text that came after the timer and before the key was let go would be lost, so the page notes what xterm.js read and sends what came later. That order was made with events in the self-test, and not seen from a real input method.

What is being composed shows at the cursor in the ink, underlined, on the terminal's ground, as macOS shows it, not on xterm.js's black plate.

Outside terminals, WebKit ends a composition before it hands over the Enter that picked a candidate, with `isComposing` already false, so that Enter would send a chat or finish a rename. A capture listener on the document stops an Enter that comes right after a composition ends, or under the composing key code 229, before any field takes it.

## Light and dark

Claude Code follows a change only with its `auto` theme, by mode 2031, and Antigravity 1.5 not at all, so an agent started in one mode draws for it until it ends. On a change to the other, `turn.ts` turns its colours over without touching the agent: every channel of a colour moves by one step, which keeps the hue.

- Text takes 255 less its lightness, which swaps the distances from black and from white and gives it back exactly when done twice.
- A ground's lightness moves on the curve x^1.4 + y^1.4 = 1, its own inverse too, so a dark plate behind code, as `#303030`, turns to a faint `#ededed` rather than a grey `#cfcfcf`; no other curve gives whole steps back exactly, so a ground comes back within three steps, and stays put after one round.

The pane takes the sixteen colours of the agent's own mode turned so, with the new ground and text; the colours the agent named in full, as red, green and blue or as one of 256, are turned in the cells xterm.js holds and in each colour sequence it writes next. A sequence cut short at the end of what was read waits for its rest.

## Tone

Agents draw their own themes in colours named in full, vivid beside a quiet palette. A theme's `tone` softens them in an agent's pane, in `turn.ts` as they are written; a shell keeps what its person chose, as a prompt's colours, with no tone and no contrast floor: every channel comes toward the colour's lightness by the share the theme keeps, which keeps the hue.

A colour darker than the terminal's ground also comes nearer it: its distance, as a share of the ground's lightness, is raised to the power 1.25, so `#e4e4e4` behind code becomes `#eeeeee`, as faint as the chat's, while dark text hardly moves and too faint a colour is still darkened to read. Text and grounds take the same, so a Powerline prompt's arrows, drawn as text in the colour of the plate they end, still match it.

Leaving the mode reverses both, within a step, and stays put after one round; one pass over the cells does a change of tone and a turn together.
