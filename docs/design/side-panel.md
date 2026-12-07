# Side panel

Agents write files; the side panel shows them without leaving Deck, as Claude's and Codex's desktop apps do. [Architecture › Files](../architecture/files.md) says how it is built.

It sits to the right of the terminal and follows the active pane: for an agent's pane the session's own folder, for a shell the folder it is in now. **Changes**, **Files** and **Web** stand once at the top right of the terminal, and ⇧⌘G, ⇧⌘E and ⌥⌘B show the first two, or the panel as it was. With both open, Changes sits above Files; the line between them and the panel's edge drag, and any section can fill the window in place of the terminal.

## Sections

- **Changes** lists every changed file at once, each against a base, with the lines it added and removed: removed lines above added ones, unchanged stretches folded. The picker at the top names the repository and what is compared, as `noema-deck main → working tree`, and offers the repositories and worktrees to compare in, those the session's agent wrote in among them, and the base: uncommitted changes, unstaged, staged, or everything on the branch since it left the default one. In an agent's pane, **This session** keeps to the files that agent wrote, as its own records tell; a shell command's writes leave no such record. **Revert** on a change puts it back at once and offers Undo. A file's button, or a double click on a line, opens it in Files.
- **Files** shows the folder as a tree, faint where the repository ignores it and coloured by change, with a dot on each folder that holds one, and the files open in tabs. Its filter (⌥⌘P) finds any file by the letters of its name; after `?` it finds text in the files, and opens a match at its line. A narrow panel shows the tree or the file, and the tree button switches.
- **Web** shows the pages the active pane serves: the ports that its program, and what it started, listen on, a page of the first in a frame, and the others to choose. The frame shows once its page has come, on the panel's own ground; a page that sets no colours of its own still draws itself light, as in any browser. An address on this Mac typed at the top shows there too, and one elsewhere opens in the browser, as does the page shown, with its button. A web address on this Mac clicked in a chat opens here. Web shows on its own, Changes and Files in its place.

## Files

- **A file** is highlighted by kind in the terminal palette's colours, and ⌘S saves it. A changed file also shows its changes since the last commit. Pictures show as pictures; a file too large or not text opens in its own app. A right click on a file, in the tree or among the changes, opens it, opens it in its own app, shows it in the Finder, or copies its path.
- **Markdown** shows as it reads, as GitHub and Obsidian show it: front matter as properties; tables with their alignment, task lists, footnotes and plain HTML; Obsidian's `[[links]]` to notes, found by name in the folder, embedded pictures, callouts that may fold, `==highlights==`, `#tags`, and `%%comments%%` left out; bold and italics that end on full-width punctuation before Chinese, as Claude's apps read them; TeX math between dollars, or between `\(` and `\)` or `\[` and `\]`, as agents write it; Mermaid diagrams in the theme's colours; and code in its language's colours with a Copy button. Source edits it, and the outline jumps to a heading. **Live preview** edits it as it reads, as Obsidian's Live Preview and Typora do: each heading, emphasis, link, list, task, quote, code block, formula and picture keeps its look, and its marks show only where the cursor is. A task's box ticks it, and ⌘-click follows a link. A Markdown file opens in whichever of the two you chose last, and Vim's keys, when chosen, work in both editors.
- **Changed elsewhere.** The panel looks again every few seconds while it shows. An open file an agent rewrote comes in by itself, keeping your place; one you have typed in keeps your text and offers **Reload** or **Save mine**. A save is refused if the file changed since it was read, so nothing is written over unseen. Unsaved text stays when a tab closes, marked in the tree, and comes back when it opens again.
- **Keys.** In the panel ⌘F and ⇧⌘F find in the file, or else in Files puts the keys in the filter, and ⌘W closes the file in front, or else the section, giving the keys back to the pane. Tab reaches the tree and the lists, the arrows move between their rows, and Return opens one. Every other shortcut works as anywhere else.

## Opened from elsewhere

Deck is where files open:

- `noema-deck open src/main.rs:12` shows a file in the window at a line, or a folder as a tree, starting Deck if need be. Given a session's ID it opens the session in its agent, as before.
- The Finder lists Deck under Open With for every text file, and Get Info can make it the default for a kind.
- A `noema-deck://open?path=…&line=…` address does the same from a page or another app. It can only show a file, never run or change one.
- What another app opens shows without its repository's changes until **Compare with Git** is pressed, since a repository can name commands for Git to run.
