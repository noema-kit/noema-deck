// The Changes section of the side panel: every changed file of a repository
// at once, each against a base, as Claude's and Codex's desktop apps review
// changes. A file's comparison is an editor made only when it scrolls into
// view; each change can be put back, which writes the file at once and offers
// an undo. A click on a line's number notes it, and the notes on the
// repository shown go to the session's chat as one message.

import { $, button, el, hold } from "./dom";
import type { Editor } from "./editor";
import { describe, empty, fileMenu, files, icon, menu, menuHeading, menuItem, nameOf, note, rowKeys, same, setChanges, shared, shortPath } from "./panel";
import type { Base, Change, Changes, Repo, Stamp } from "./types";

/** What the section asks of the rest of the panel. */
export interface ChangesHost {
  /** Opens a file in the Files section, at a line if given. */
  open(path: string, line?: number | null): void;
  /** Lets Git run in a folder another program opened. */
  trust(): void;
}

const BASES: [Base, string][] = [
  ["uncommitted", "Uncommitted changes"],
  ["unstaged", "Unstaged changes"],
  ["staged", "Staged changes"],
  ["branch", "All changes on this branch"],
];
const OPEN_FIRST = 24; // Files past this many start folded, so a long list opens quickly.
const LINE = 19; // About how tall a line of a comparison is, to hold its room before it is made.

/** A changed file as the section shows it. */
interface Shown {
  change: Change;
  node: HTMLElement;
  head: HTMLElement;
  body: HTMLElement;
  open: boolean;
  editor: Editor | null;
  stamp: Stamp | null; // The file as its comparison was made, or as a put-back wrote it.
  wrote: Stamp | null; // The file as a put-back wrote it, until the list has caught up.
  making: number; // Counts the comparisons asked for, so only the latest is shown.
  saving: Promise<unknown>; // Put-backs are written one after another.
}

let host: ChangesHost;
const state = {
  base: "uncommitted" as Base,
  repo: null as string | null, // A repository chosen in the picker, rather than the followed folder's.
  own: null as string | null, // The followed folder's repository.
  sessionOnly: true,
  index: false, // Whether the files show as a list to pick from, rather than every comparison.
  changes: null as Changes | null,
  asked: 0, // Counts the looks asked for, so only the latest is drawn.
  shown: new Map<string, Shown>(), // By the file's full path.
  opened: new Map<string, boolean>(), // Files the person folded or unfolded, by full path.
};
const byBody = new WeakMap<Element, Shown>();
/** What the person noted on lines of the changes, by repository, file and line, until sent. */
const notes: { root: string; path: string; line: number; text: string; note: string }[] = [];
let notesBox: HTMLElement;
let notesOn: string | null = null; // The repository whose notes show: only those show and go.
const here = () => notes.filter((kept) => kept.root === notesOn);
let watcher: IntersectionObserver;

const fullOf = (change: Change) => `${state.changes?.root}/${change.path}`;
const folder = () => state.repo ?? shared.context?.root ?? null;
/** Whether the changes read are the followed folder's uncommitted ones, which colour the tree. */
const colouring = () => !state.repo && state.base === "uncommitted";

/** What the section lists: only the session's files while that is asked for and the session wrote any here. */
function visible() {
  const { changes } = state;
  if (!changes?.root) return [];
  if (!state.sessionOnly || !changes.written || state.repo) return changes.files;
  const wrote = new Set(changes.written);
  return changes.files.filter((change) => wrote.has(change.path) || (change.from !== undefined && wrote.has(change.from)));
}

/** Asks again for the changes, and draws what changed. Answers whether the tree's colours were read too. */
export async function refreshChanges() {
  const where = folder();
  if (!where || (shared.context?.quiet && !state.repo)) {
    draw();
    return false;
  }
  const turn = ++state.asked;
  const session = state.repo ? null : shared.context?.session;
  const reply = await files("changes", { folder: where, session, base: state.base }).catch((error: Error) => ({ error }));
  if (turn !== state.asked || where !== folder()) return false;
  if ("error" in reply) {
    drawError(reply.error.message);
    return false;
  }
  const changes = reply.changes ?? null;
  if (!state.repo) state.own = changes?.root ?? null;
  if (colouring()) setChanges(changes);
  if (!same(changes, state.changes)) {
    state.changes = changes;
    draw();
  }
  return colouring();
}

/** Starts again from the followed folder, as when another pane is chosen. */
export function changesFollow() {
  state.repo = null;
  restart();
}

/** Forgets what was read and drawn, to read again for another repository or base. */
function restart() {
  state.changes = null;
  state.asked += 1;
  for (const shown of state.shown.values()) forget(shown);
  state.shown.clear();
  draw();
}

function forget(shown: Shown) {
  shown.editor?.destroy();
  watcher.unobserve(shown.body);
}

// Drawing

/** Fills `list` with `rows`, unless it already shows what `key` names. */
function fill(list: HTMLElement, key: string, ...rows: HTMLElement[]) {
  if (list.dataset.shows === key) return;
  list.dataset.shows = key;
  list.replaceChildren(...rows);
}

function drawError(message: string) {
  $("changes-summary").replaceChildren();
  fill($("changes-list"), `error ${message}`, empty("Git could not compare", message));
}

function draw() {
  drawPicker();
  if ((state.changes?.root ?? null) !== notesOn) drawNotes();
  const { changes } = state;
  const list = $("changes-list");
  const summary = $("changes-summary");
  const index = $("changes-index");
  index.hidden = !state.index || !changes?.root;
  list.hidden = !index.hidden;
  const where = folder();
  if (!where || !changes?.root) summary.replaceChildren();
  if (!where) return fill(list, "none", empty("No changes yet", "Open a session or a shell to see what it changed."));
  if (shared.context?.quiet && !state.repo) {
    const ask = el("li", { className: "side-empty" }, el("p", { className: "lead", textContent: "Opened from another app" }), el("p", { textContent: "Deck runs Git in a folder you open only once you ask." }));
    ask.append(button("primary", "Compare with Git", "Read this folder's changes", () => host.trust()));
    return fill(list, `quiet ${where}`, ask);
  }
  if (!changes) return fill(list, "reading", note("Reading the changes…"));
  if (!changes.root) return fill(list, `outside ${where}`, empty("Not in a Git repository", `${shortPath(where)} has no history to compare with.`));

  const shownFiles = visible();
  const added = shownFiles.reduce((sum, change) => sum + (change.added ?? 0), 0);
  const removed = shownFiles.reduce((sum, change) => sum + (change.removed ?? 0), 0);
  const session = Boolean(changes.written) && !state.repo;
  hold(
    summary,
    el("span", { className: "count", textContent: shownFiles.length === 1 ? "1 file" : `${shownFiles.length} files` }),
    el("span", { className: "counts" }, el("span", { className: "plus", textContent: added ? `+${added}` : "" }), el("span", { className: "minus", textContent: removed ? `−${removed}` : "" })),
    el("span", { className: "gap" }),
    session && button(`session-chip${state.sessionOnly ? " on" : ""}`, "This session", "Only the files this session's agent wrote", () => {
      state.sessionOnly = !state.sessionOnly;
      draw();
    }),
    button(state.index ? "tool on" : "tool", icon("outline"), state.index ? "Show every change" : "List the files", () => {
      state.index = !state.index;
      draw();
    }),
    !state.index && button("tool", icon("unfoldAll"), "Unfold every file", () => foldAll(false)),
    !state.index && button("tool", icon("foldAll"), "Fold every file", () => foldAll(true)),
  );
  if (state.index) drawIndex(shownFiles);

  // Rows are kept while their file is still listed, and made again only where the file changed.
  const wanted = new Set(shownFiles.map(fullOf));
  for (const [path, shown] of state.shown) {
    if (wanted.has(path)) continue;
    forget(shown);
    state.shown.delete(path);
  }
  const rows = shownFiles.map((change, at) => {
    const path = fullOf(change);
    const shown = state.shown.get(path);
    if (!shown) {
      const made = row(change, state.opened.get(path) ?? at < OPEN_FIRST);
      state.shown.set(path, made);
      return made.node;
    }
    if (!same(shown.change, change)) {
      // The file as a put-back left it is what its editor already shows.
      const own = shown.wrote !== null && same(change.stamp, shown.wrote);
      const before = shown.change;
      const stale = !same(shown.stamp, change.stamp) || before.kind !== change.kind || before.added !== change.added || before.removed !== change.removed;
      shown.change = change;
      shown.wrote = null;
      drawHead(shown);
      if (stale && !own) remake(shown);
    }
    return shown.node;
  });
  if (!rows.length) {
    const none = changes.files.length && session && state.sessionOnly ? "This session left no change here." : "Nothing to compare: the work matches.";
    rows.push(empty("No changes", none));
  }
  if (changes.more) rows.push(note(`${changes.more} more not shown`));
  // Moving a row would make its editor measure itself again, so rows stay put when the order holds.
  fill(list, rows.map((node) => node.dataset.path ?? node.textContent).join("\n"), ...rows);
}

/** The changed files as a list: a click shows that file's change among the rest. */
function drawIndex(shownFiles: Change[]) {
  $("changes-index").replaceChildren(
    ...shownFiles.map((change) => {
      const item = el("li", { className: "side-row change", title: change.path, tabIndex: -1 }, ...describe(change));
      item.dataset.kind = change.kind;
      item.addEventListener("click", () => {
        state.index = false;
        draw();
        const shown = state.shown.get(fullOf(change));
        if (!shown) return;
        setOpen(shown, true);
        shown.node.scrollIntoView({ block: "start" });
      });
      return item;
    }),
  );
}

/** The picker's label: the repository, then what is compared with what, as `Noema main → working tree`. */
function drawPicker() {
  const picker = $("changes-picker");
  const { changes } = state;
  const root = changes?.root ?? folder();
  const branch = changes?.branch ?? "HEAD";
  const [from, to] = {
    uncommitted: [branch, "working tree"],
    unstaged: ["index", "working tree"],
    staged: [branch, "index"],
    branch: [changes?.against ?? "base", "working tree"],
  }[state.base];
  const name = el("span", { className: "repo", textContent: changes?.name ?? (root ? nameOf(root) : "Changes") });
  if (changes && !changes.root) picker.replaceChildren(name, el("span", { className: "to", textContent: "not in Git" }), icon("fold"));
  else picker.replaceChildren(name, el("span", { className: "from", textContent: from }), el("span", { className: "arrow", textContent: "→" }), el("span", { className: "to", textContent: to }), icon("fold"));
  picker.title = root ? `${shortPath(root)}: ${BASES.find(([base]) => base === state.base)![1].toLowerCase()}` : "";
}

/** Offers the repositories and worktrees to compare in, and what to compare against. */
async function openPicker() {
  const context = shared.context;
  const reply = context && !context.quiet ? await files("repos", { folder: context.root, session: context.session }).catch(() => null) : null;
  const repos: Repo[] = reply?.repos ?? [];
  const current = state.changes?.root ?? null;
  const choices = repos.map((repo) =>
    menuItem(repo.worktree ? `${repo.name} · ${nameOf(repo.root)}` : repo.name, () => choose(repo.root === state.own ? null : repo.root, state.base), {
      on: repo.root === current,
      hint: [repo.worktree ? "worktree" : "", repo.branch ?? "detached"].filter(Boolean).join(" · "),
      title: shortPath(repo.root),
    }),
  );
  const bases = BASES.map(([base, label]) =>
    menuItem(label, () => choose(state.repo, base), { on: base === state.base, hint: base === "branch" && state.changes?.against ? `since ${state.changes.against}` : undefined }),
  );
  menu($("changes-picker"), [choices.length ? menuHeading("Repository") : null, ...choices, menuHeading("Compare"), ...bases]);
}

/** Compares in `repo`, or the followed folder's own with null, against `base`. */
function choose(repo: string | null, base: Base) {
  if (repo === state.repo && base === state.base) return;
  state.repo = repo;
  state.base = base;
  restart();
  refreshChanges();
}

function foldAll(folded: boolean) {
  for (const [path, shown] of state.shown) {
    state.opened.set(path, !folded);
    setOpen(shown, !folded);
  }
}

/** A file's row: its header, then its comparison, made when it comes into view. */
function row(change: Change, open: boolean): Shown {
  const head = el("div", { className: "change-head", tabIndex: -1 });
  const body = el("div", { className: "change-body" });
  const node = el("li", { className: "change-file" }, head, body);
  const shown: Shown = { change, node, head, body, open, editor: null, stamp: null, wrote: null, making: 0, saving: Promise.resolve() };
  node.dataset.path = fullOf(change);
  byBody.set(body, shown);
  head.addEventListener("click", () => {
    state.opened.set(fullOf(shown.change), !shown.open);
    setOpen(shown, !shown.open);
  });
  head.addEventListener("contextmenu", (event) => fileMenu(head, fullOf(shown.change), event, shown.change.kind === "deleted" ? undefined : () => host.open(fullOf(shown.change))));
  drawHead(shown);
  setOpen(shown, open);
  return shown;
}

function drawHead(shown: Shown) {
  const { change, head } = shown;
  head.dataset.kind = change.kind;
  head.title = change.from ? `${change.from} → ${change.path}` : change.path;
  hold(
    head,
    el("span", { className: "chevron" }, icon("fold")),
    ...describe(change),
    change.kind !== "deleted" && button("tool", icon("file"), "Open the file", () => host.open(fullOf(change))),
  );
}

function setOpen(shown: Shown, open: boolean) {
  shown.open = open;
  shown.node.classList.toggle("open", open);
  if (!open) return watcher.unobserve(shown.body);
  // Room for the change before it is drawn, so the list does not jump as editors are made.
  if (!shown.editor) shown.body.style.minHeight = `${Math.min(40, (shown.change.added ?? 0) + (shown.change.removed ?? 0) + 6) * LINE}px`;
  watcher.observe(shown.body);
}

/** Makes a file's comparison, once its row is open and near the view. */
async function make(shown: Shown) {
  if (!shown.open || shown.editor) return;
  const turn = ++shown.making;
  const path = fullOf(shown.change);
  const base = state.base;
  const reply = await files("diff", { path, from: shown.change.from ?? null, base }).catch((error: Error) => (shown.body.replaceChildren(note(error.message)), null));
  const diff = reply?.diff;
  if (!diff || turn !== shown.making || state.shown.get(path) !== shown || !shown.open) return;
  shown.body.style.minHeight = "";
  if (diff.binary || (diff.file && diff.file.text === undefined)) return shown.body.replaceChildren(note(diff.file?.large ? "Too large to compare here." : "Not text."));
  const { makeEditor } = await import("./editor");
  if (turn !== shown.making) return;
  const holder = el("div", { className: "change-editor" });
  shown.body.replaceChildren(holder);
  shown.stamp = diff.file?.stamp ?? null;
  shown.editor = makeEditor(holder, {
    name: nameOf(path),
    text: diff.file?.text ?? "",
    original: diff.before,
    writable: false,
    // What was staged cannot be taken back here; every other change can, into the work tree.
    revertable: base !== "staged" && Boolean(diff.file?.writable),
    reverted: () => (shown.saving = shown.saving.then(() => saveRevert(shown))),
    opened: (line) => host.open(path, line),
    noted: (line, text) => addNote(shown.change.path, line, text),
    inline: true,
  });
}

/** Notes a line of the repository shown, or brings its note forward to type in. */
function addNote(path: string, line: number, text: string) {
  const root = state.changes?.root;
  if (!root) return;
  let found = notes.find((kept) => kept.root === root && kept.path === path && kept.line === line);
  if (!found) {
    found = { root, path, line, text, note: "" };
    notes.push(found);
  }
  drawNotes();
  notesBox.querySelectorAll("textarea")[here().indexOf(found)]?.focus();
}

/** The notes shown as one message to the agent: where each is, the line it is on, and what was said of it. */
const noted = () => ["Notes on the changes:", ...here().filter((kept) => kept.note.trim()).map((kept) => `${kept.path}:${kept.line}: ${kept.note.trim()}\n> ${kept.text.trim()}`)].join("\n\n");

/** Sends the notes shown to the session's chat, and lets them go once it took them. */
function sendNotes() {
  if (!here().some((kept) => kept.note.trim())) return;
  if (!shared.lent.say(noted())) return shared.lent.toast("Notes go to a session that runs as a chat");
  for (const kept of here()) notes.splice(notes.indexOf(kept), 1);
  drawNotes();
}

/** Draws the notes on the repository shown over its changes, each with the file and line it is on, which opens there. */
function drawNotes() {
  notesOn = state.changes?.root ?? null;
  const shown = here();
  notesBox.hidden = !shown.length;
  const rows = shown.map((kept) => {
    const field = el("textarea", { rows: 1, value: kept.note, placeholder: "Note for the agent" });
    field.addEventListener("input", () => (kept.note = field.value));
    field.addEventListener("keydown", (event) => event.key === "Enter" && (event.metaKey || event.ctrlKey) && (event.preventDefault(), sendNotes()));
    const where = el("button", { type: "button", className: "where", textContent: `${nameOf(kept.path)}:${kept.line}`, title: kept.text.trim() });
    where.addEventListener("click", () => host.open(`${kept.root}/${kept.path}`, kept.line));
    const drop = button("tool", icon("close"), "Drop this note", () => {
      notes.splice(notes.indexOf(kept), 1);
      drawNotes();
    });
    return el("div", { className: "change-note" }, where, field, drop);
  });
  const send = button("send", "Send to agent", "Send the notes to the session's chat as one message (⌘⏎)", sendNotes);
  notesBox.replaceChildren(...rows, send);
}

/** Makes a file's comparison again, after the file changed. */
function remake(shown: Shown) {
  shown.making += 1;
  shown.editor?.destroy();
  shown.editor = null;
  if (!shown.open) return;
  watcher.unobserve(shown.body);
  watcher.observe(shown.body);
}

/** Writes a file after one of its changes was put back, and offers to undo it. */
async function saveRevert(shown: Shown) {
  const path = fullOf(shown.change);
  const editor = shown.editor;
  if (!editor) return;
  const before = (await files("read", { path }).catch(() => null))?.file;
  const reply = await files("write", { path, text: editor.text(), opened: shown.stamp }).catch((error: Error) => (shared.lent.toast(error.message), null));
  if (!reply) return;
  if (reply.conflict) {
    shared.lent.toast(`${nameOf(path)} changed on disk; nothing was put back`);
    return remake(shown);
  }
  shown.stamp = shown.wrote = reply.file?.stamp ?? null;
  const undo = before?.text;
  const wrote = shown.stamp;
  shared.lent.toast(`Put back a change in ${nameOf(path)}`, undo === undefined ? undefined : {
    label: "Undo",
    act: async () => {
      const again = await files("write", { path, text: undo, opened: wrote }).catch((error: Error) => (shared.lent.toast(error.message), null));
      if (again?.conflict) shared.lent.toast(`${nameOf(path)} changed again; the change stays put back`);
      remake(shown);
      refreshChanges();
    },
  });
  refreshChanges();
}

export function setupChanges(given: ChangesHost) {
  host = given;
  notesBox = el("div", { className: "change-notes", hidden: true });
  $("changes-list").before(notesBox);
  watcher = new IntersectionObserver((entries) => {
    for (const entry of entries) {
      const shown = byBody.get(entry.target);
      if (entry.isIntersecting && shown) make(shown);
    }
  }, { root: $("changes-list"), rootMargin: "600px 0px" });
  $("changes-picker").addEventListener("click", openPicker);
  rowKeys($("changes-index"));
  rowKeys($("changes-list"), ".change-head");
}
