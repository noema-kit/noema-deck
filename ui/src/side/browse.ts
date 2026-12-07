// The Files section of the side panel: the followed folder as a tree, a
// filter that finds any file by name and, after `?`, any text in the files,
// and the files open in tabs, to read, edit, preview as Markdown or edit it
// as it reads, or compare with their last commit.

import { $, button, el, hold, keep, kept } from "../shared/dom";
import type { Editor } from "./editor";
import type { Links } from "../markdown/markdown";
import { fileMenu, files, icon, letter, note, rowKeys, same, shared } from "./panel";
import { menu, menuItem } from "../shared/menu";
import { inside, nameOf, parentOf, relative, score, shortPath, slash } from "../shared/path";
import { watch } from "../settings/theme";
import type { ChangeKind, Listing, OpenedFile, Stamp } from "../shared/types";

type Mode = "file" | "preview" | "live" | "diff";

/** A file open in a tab. */
interface Doc {
  path: string;
  mode: Mode;
  node: HTMLElement; // What the tab shows, kept while another tab is in front.
  editor: Editor | null;
  stamp: Stamp | null;
  writable: boolean;
  /** Whether the editor holds text not saved. */
  dirty: boolean;
  /** Set when the file changed on disk while it had unsaved changes, or a save found it changed. */
  clash: "changed" | "conflict" | null;
  /** The text a preview last drew, so it is drawn again only when that changes. */
  previewed?: string;
  outline: { id: string; text: string; level: number }[];
  turn: number; // Counts the loads asked for, so only the latest shows.
  loading?: Promise<unknown>;
  saving: Promise<unknown>; // Saves go one after another.
}

const MARKDOWN = /\.(md|markdown|mdx)$/i;
/** How a Markdown file opens: drawn to read, or drawn as it reads and editable, as last chosen. */
const markdownView = (): Mode => (kept("markdown-view") === "live" ? "live" : "preview");
const WIDE = 620; // The narrowest the section shows the tree beside a file.
const SHOWN_MOST = 200; // The most names a filter lists.
const NAMES_FOR = 10_000; // How long the names of every file are trusted, in milliseconds.

const state = {
  open: new Map<string, Set<string>>(), // The folders unfolded under each root.
  listings: new Map<string, Listing>(),
  docs: [] as Doc[],
  active: null as Doc | null,
  /** What was typed and not saved in a file whose editor closed, and the file as it was then. */
  drafts: new Map<string, { text: string; stamp: Stamp | null }>(),
  tree: true, // Whether a wide section shows the tree beside the file.
  picking: true, // Whether a narrow section shows the tree rather than the file.
  names: null as { root: string; at: number; names: Promise<string[]> } | null,
  query: "",
  found: 0, // The filter's chosen result.
  searching: 0, // Counts the searches asked for, so only the latest shows.
  entering: null as string | null, // A folder just unfolded, whose rows settle in.
  stale: false, // Whether the tree's colours changed while the section was hidden.
};

const home = () => shared.context?.root ?? "";
const kindOf = (path: string) => {
  const { changes } = shared;
  if (!changes?.root || !inside(path, changes.root)) return undefined;
  return changes.files.find((change) => `${changes.root}/${change.path}` === path)?.kind;
};
const unsaved = (path: string) => state.drafts.has(path) || state.docs.some((doc) => doc.path === path && doc.dirty);
const rowOf = (path: string) => $("files-tree").querySelector<HTMLElement>(`.side-row[data-path="${CSS.escape(path)}"]`);

// The tree

/** Lists `folders`, and draws the tree again when one of them changed, unless told not to. */
async function listFolders(folders: string[], redraw = true) {
  const reply = await files("list", { folders }).catch(() => null);
  let changed = false;
  for (const listing of reply?.folders ?? []) {
    if (!same(state.listings.get(listing.folder), listing)) changed = true;
    state.listings.set(listing.folder, listing);
  }
  if (changed && redraw) drawTree();
}

/** Each changed file by its full path, and the folders that hold one, by the kind they hold. */
function marks() {
  const kinds = new Map<string, ChangeKind>();
  const holding = new Map<string, ChangeKind>();
  const { changes } = shared;
  if (!changes?.root) return { kinds, holding };
  for (const change of changes.files) {
    const path = `${changes.root}/${change.path}`;
    kinds.set(path, change.kind);
    for (let folder = parentOf(path); inside(folder, changes.root); folder = parentOf(folder)) {
      if (!holding.has(folder) || change.kind === "modified") holding.set(folder, change.kind);
      if (folder === changes.root) break;
    }
  }
  return { kinds, holding };
}

function drawTree() {
  if (state.query) return;
  state.stale = false;
  const root = home();
  const list = $("files-tree");
  $("files-root").textContent = root ? shortPath(root) : "";
  $("files-root").title = root;
  if (!root) return list.replaceChildren(note("Open a session or a shell to see the files it works on."));
  if (!state.listings.has(root)) return void listFolders([root]);
  const open = state.open.get(root) ?? new Set();
  const found = marks();
  const rows: HTMLElement[] = [];
  const add = (folder: string, depth: number) => {
    const listed = state.listings.get(folder);
    if (!listed) return;
    if (listed.missing) rows.push(note("This folder is gone.", depth));
    for (const entry of listed.entries) {
      const path = `${slash(folder)}/${entry.name}`;
      const unfolded = entry.dir && open.has(path);
      const row = treeRow(path, entry.name, entry.dir, unfolded, depth, entry.ignored, entry.dir ? found.holding.get(path) : found.kinds.get(path));
      row.classList.toggle("enter", folder === state.entering);
      rows.push(row);
      if (unfolded) add(path, depth + 1);
    }
    if (listed.more) rows.push(note(`${listed.more} more not shown`, depth));
  };
  add(root, 0);
  list.replaceChildren(...rows);
}

function treeRow(path: string, name: string, dir: boolean, unfolded: boolean, depth: number, ignored: boolean, kind: ChangeKind | undefined) {
  const row = el("li", { className: "side-row", title: shortPath(path), tabIndex: -1 });
  row.dataset.path = path;
  row.style.setProperty("--depth", String(depth));
  row.classList.toggle("ignored", ignored);
  row.classList.toggle("on", state.active?.path === path);
  row.classList.toggle("unsaved", !dir && unsaved(path));
  if (kind) row.dataset.kind = kind;
  hold(
    row,
    el("span", { className: `chevron${unfolded ? " open" : ""}` }, dir && icon("fold")),
    icon(dir ? (unfolded ? "folderOpen" : "folder") : "file"),
    el("span", { className: "name", textContent: name }),
    kind && (dir ? el("i", { className: "dot" }) : letter(kind)),
  );
  row.addEventListener("click", () => (dir ? toggleFolder(path) : openFile(path)));
  row.addEventListener("contextmenu", (event) => fileMenu(row, path, event, dir ? undefined : () => openFile(path)));
  return row;
}

/** The folders unfolded under the followed folder, kept for it. */
function unfolded() {
  const root = home();
  const open = state.open.get(root) ?? new Set<string>();
  state.open.set(root, open);
  return open;
}

async function toggleFolder(path: string) {
  const open = unfolded();
  if (open.delete(path)) return drawTree();
  open.add(path);
  if (!state.listings.has(path)) await listFolders([path], false);
  state.entering = path;
  drawTree();
  state.entering = null;
}

/** Unfolds the folders down to `path`, so the tree shows it. */
function reveal(path: string) {
  const root = home();
  if (!root || !inside(path, root)) return;
  const open = unfolded();
  const folders: string[] = [];
  for (let folder = parentOf(path); folder.length > root.length; folder = parentOf(folder)) folders.push(folder);
  if (folders.every((folder) => open.has(folder) && state.listings.has(folder))) return;
  for (const folder of folders) open.add(folder);
  listFolders([root, ...folders.filter((folder) => !state.listings.has(folder))], false).then(drawTree);
}

// Finding files by name, and text in them

/** The names of every file under the followed folder, asked for again once they are older than a few seconds. */
function names() {
  const root = home();
  if (state.names?.root !== root || Date.now() - state.names.at > NAMES_FOR) {
    const asked = files("names", { folder: root }).then((reply) => reply.names ?? [], () => []);
    state.names = { root, at: Date.now(), names: asked };
  }
  return state.names.names;
}

/** A row the filter found: a file's name and folder. */
function foundRow(name: string, className: string) {
  return el("li", { className: `side-row ${className}`, title: name, tabIndex: -1 }, icon("file"), el("span", { className: "name", textContent: nameOf(name) }), el("span", { className: "folder", textContent: parentOf(`/${name}`).slice(1) }));
}

/** Draws what the filter finds: names, or after `?`, places where text occurs. */
async function filter() {
  const turn = ++state.searching;
  const query = state.query;
  const list = $("files-tree");
  if (!query) return drawTree();
  if (query.startsWith("?")) {
    const text = query.slice(1).trim();
    if (text.length < 2) return list.replaceChildren(note("Type what to look for in the files."));
    await new Promise((wait) => setTimeout(wait, 200));
    if (turn !== state.searching) return;
    list.replaceChildren(note("Searching…"));
    const reply = await files("grep", { folder: home(), text }).catch((error: Error) => (list.replaceChildren(note(error.message)), null));
    if (turn !== state.searching || !reply) return;
    const found = reply.matches ?? [];
    if (!found.length) return list.replaceChildren(note("Found nowhere."));
    const rows: HTMLElement[] = [];
    let last = "";
    for (const match of found) {
      if (match.path !== last) rows.push(foundRow((last = match.path), "found-file"));
      const line = el("li", { className: "side-row found-line", tabIndex: -1 }, el("span", { className: "number", textContent: String(match.line) }), highlighted(match.text, text));
      line.addEventListener("click", () => openFile(`${home()}/${match.path}`, { line: match.line }));
      rows.push(line);
    }
    if (reply.more) rows.push(note("More places than shown."));
    return list.replaceChildren(...rows);
  }
  const all = await names();
  if (turn !== state.searching) return;
  const lower = query.toLowerCase();
  const ranked = all.map((name) => [name, score(name, lower)] as const).filter(([, points]) => points >= 0).sort((a, b) => b[1] - a[1]).slice(0, SHOWN_MOST);
  if (!ranked.length) return list.replaceChildren(note("No file has that name."));
  state.found = 0;
  list.replaceChildren(
    ...ranked.map(([name], at) => {
      const row = foundRow(name, `found-name${at === 0 ? " on" : ""}`);
      row.addEventListener("click", () => openFile(`${home()}/${name}`));
      return row;
    }),
  );
}

/** Moves the filter's choice `by` rows, without ranking the names again. */
function choose(by: number) {
  const rows = [...$("files-tree").querySelectorAll<HTMLElement>(".found-name")];
  if (!rows.length) return;
  state.found = Math.max(0, Math.min(rows.length - 1, state.found + by));
  rows.forEach((row, at) => row.classList.toggle("on", at === state.found));
  rows[state.found].scrollIntoView({ block: "nearest" });
}

/** `text` with `query` marked where it occurs, in either case. */
function highlighted(text: string, query: string) {
  const span = el("span", { className: "found-text" });
  const at = text.toLowerCase().indexOf(query.toLowerCase());
  if (at < 0) span.textContent = text;
  else span.append(text.slice(0, at), el("mark", { textContent: text.slice(at, at + query.length) }), text.slice(at + query.length));
  return span;
}

/** Puts the keys in the filter, as ⌘P does. */
export function focusFilter() {
  state.tree = state.picking = true;
  layout();
  $("files-filter").focus();
  $("files-filter").select();
}

// Tabs and the open file

const narrow = () => $("files-section").clientWidth < WIDE;

/** Shows or hides the tree: beside the file in a wide section, in its place in a narrow one. */
function toggleTree() {
  if (narrow()) state.picking = !state.picking || !state.active;
  else state.tree = !state.tree;
  layout();
}

/** Lays the section out by its width: the file and the tree side by side, or one at a time. */
function layout() {
  const thin = narrow();
  const treeShown = thin ? state.picking || !state.active : state.tree;
  $("files-section").classList.toggle("tree-only", thin && treeShown);
  $("files-section").classList.toggle("file-only", !treeShown);
  $("files-tree-toggle").classList.toggle("on", treeShown);
}

function drawTabs() {
  const tabs = $("files-tabs");
  if (!state.docs.length) return tabs.replaceChildren(el("span", { className: "title", textContent: "Files" }));
  tabs.replaceChildren(
    ...state.docs.map((doc) => {
      const tab = el(
        "div",
        { className: `tab${doc === state.active ? " on" : ""}`, title: shortPath(doc.path) },
        el("span", { className: "name", textContent: nameOf(doc.path) }),
        unsaved(doc.path) && el("i", { className: "unsaved-dot", title: "Not saved" }),
        button("tool", icon("close"), "Close", () => closeDoc(doc)),
      );
      tab.addEventListener("click", () => activate(doc));
      tab.addEventListener("auxclick", (event) => event.button === 1 && closeDoc(doc));
      return tab;
    }),
  );
  tabs.querySelector(".tab.on")?.scrollIntoView({ block: "nearest", inline: "nearest" });
}

/** Opens the file at `path` in a tab, at a line if given, as itself, a preview or a comparison. */
export async function openFile(path: string, options: { line?: number | null; column?: number | null; mode?: Mode } = {}) {
  let doc = state.docs.find((open) => open.path === path);
  const view = markdownView();
  const wanted = options.mode ?? (doc ? doc.mode : MARKDOWN.test(path) && !(options.line && view === "preview") ? view : "file");
  if (!doc) {
    doc = { path, mode: wanted, node: el("div", { className: "doc" }), editor: null, stamp: null, writable: false, dirty: false, clash: null, outline: [], turn: 0, saving: Promise.resolve() };
    state.docs.push(doc);
    $("files-docs").append(doc.node);
  }
  activate(doc);
  reveal(path);
  if (doc.mode !== wanted || (!doc.editor && !doc.loading && doc.previewed === undefined)) await load(doc, wanted);
  else await doc.loading;
  if (options.line) {
    if (doc.mode === "preview") await load(doc, "file");
    doc.editor?.goTo(options.line, options.column ?? 1);
  }
  if (doc.mode !== "preview") doc.editor?.view.focus();
}

/** Brings `doc`'s tab to the front. */
function activate(doc: Doc) {
  const was = state.active;
  state.active = doc;
  state.picking = false;
  for (const open of state.docs) open.node.hidden = open !== doc;
  $("files-empty").hidden = true;
  drawTabs();
  drawHead();
  layout();
  if (was) rowOf(was.path)?.classList.remove("on");
  rowOf(doc.path)?.classList.add("on");
}

/** Closes a tab, keeping what was typed and not saved, and shows the next one. Answers whether one was open. */
export function closeDoc(doc = state.active) {
  if (!doc) return false;
  keepDraft(doc);
  doc.turn += 1;
  doc.editor?.destroy();
  doc.node.remove();
  const at = state.docs.indexOf(doc);
  state.docs.splice(at, 1);
  rowOf(doc.path)?.classList.remove("on");
  if (state.active === doc) {
    const next = state.docs[Math.min(at, state.docs.length - 1)];
    state.active = null;
    if (next) activate(next);
    else {
      $("files-empty").hidden = false;
      state.picking = true;
      drawHead();
      layout();
    }
  }
  drawTabs();
  return true;
}

/** Keeps what was typed in `doc`'s editor, which is going away, to come back in the next one. */
function keepDraft(doc: Doc) {
  if (doc.dirty && doc.editor) state.drafts.set(doc.path, { text: doc.editor.text(), stamp: doc.stamp });
}

/** Marks `doc` as holding unsaved text or not, as its editor says when that changes. */
function dirtied(doc: Doc, dirty: boolean) {
  doc.dirty = dirty;
  if (!dirty) state.drafts.delete(doc.path);
  rowOf(doc.path)?.classList.toggle("unsaved", unsaved(doc.path));
  drawTabs();
  if (doc === state.active) drawHead();
}

/** Reads a file for `mode` and shows it: an editor, a preview, a picture, or a note with its own app. */
async function load(doc: Doc, mode: Mode) {
  const turn = ++doc.turn;
  keepDraft(doc);
  doc.mode = mode;
  const work = (async () => {
    let file: OpenedFile | null;
    let before: string | null | undefined;
    if (mode === "diff") {
      const reply = await files("diff", { path: doc.path, from: null, base: "uncommitted" });
      file = reply.diff?.file ?? null;
      before = reply.diff?.before ?? null;
    } else file = (await files("read", { path: doc.path })).file ?? null;
    if (turn !== doc.turn) return;
    doc.stamp = file?.stamp ?? null;
    doc.writable = Boolean(file?.writable);
    const draft = state.drafts.get(doc.path);
    // Typing kept from before the file changed on disk is still offered, and the change said.
    if (draft && file && !same(draft.stamp, file.stamp)) doc.clash = "changed";
    doc.editor?.destroy();
    doc.editor = null;
    doc.dirty = false;
    if (mode === "preview" && file?.text !== undefined) return preview(doc, draft?.text ?? file.text);
    doc.previewed = undefined;
    doc.outline = [];
    if (file?.picture) return doc.node.replaceChildren(el("div", { className: "picture" }, el("img", { src: file.picture, alt: nameOf(doc.path) })));
    if (!file || file.text === undefined) {
      const why = !file ? "This file is gone." : file.large ? "This file is too large to open here." : "This file is not text.";
      return doc.node.replaceChildren(el("div", { className: "side-empty" }, el("p", { textContent: why }), file && button("primary", "Open in its app", "Open in its own app", () => shared.lent.outside(doc.path))));
    }
    const [{ makeEditor }, prose] = await Promise.all([import("./editor"), mode === "live" ? import("./live").then(({ live }) => live(parentOf(doc.path), linksOf(doc))) : undefined]);
    if (turn !== doc.turn) return;
    const holder = el("div", { className: "editor" });
    doc.node.replaceChildren(holder);
    doc.editor = makeEditor(holder, {
      name: nameOf(doc.path),
      text: file.text,
      original: mode === "diff" ? (before ?? null) : undefined,
      writable: doc.writable,
      changed: (dirty) => dirtied(doc, dirty),
      save: () => saveDoc(),
      prose,
    });
    // What was typed before the file last closed comes back, still unsaved.
    if (draft && draft.text !== file.text) doc.editor.view.dispatch({ changes: { from: 0, to: doc.editor.view.state.doc.length, insert: draft.text } });
  })().catch((error: Error) => doc.node.replaceChildren(note(error.message)));
  doc.loading = work;
  await work;
  if (state.active === doc) drawHead();
}

/**
 * The file an Obsidian link names, as Obsidian finds it: a path from the
 * followed folder or from the note's own, else a file of that name anywhere,
 * the one with the shortest path first. A name without a kind is a note.
 */
async function resolve(name: string, from: string) {
  const root = home();
  const all = await names();
  const wanted = name.trim().replace(/^\/+/, "");
  const file = /\.\w+$/.test(wanted) ? wanted : `${wanted}.md`;
  const here = relative(from, root) ?? "";
  for (const path of [here ? `${here}/${file}` : file, file]) if (all.includes(path)) return `${root}/${path}`;
  const tail = `/${file.toLowerCase()}`;
  const found = all.filter((path) => `/${path.toLowerCase()}`.endsWith(tail)).sort((a, b) => a.length - b.length)[0];
  return found ? `${root}/${found}` : null;
}

/** Where the links in a Markdown file lead, and the pictures it shows. */
const linksOf = (doc: Doc): Links => ({
  open: (path, line) => openFile(path, { line }),
  web: (address) => shared.lent.outside(address),
  picture: async (path) => (await files("read", { path }).catch(() => null))?.file?.picture ?? null,
  resolve: (name) => resolve(name, parentOf(doc.path)),
});

/** Draws a Markdown file as it reads, unless it already shows that text; `again` draws it anyway, as a new look asks. */
async function preview(doc: Doc, text: string, again = false) {
  if (!again && doc.previewed === text && doc.node.querySelector(".preview")) return;
  const { render } = await import("../markdown/markdown");
  if (!state.docs.includes(doc) || doc.mode !== "preview") return;
  const scroll = el("div", { className: "preview" });
  const top = doc.node.querySelector(".preview")?.scrollTop ?? 0;
  doc.outline = render(scroll, text, parentOf(doc.path), linksOf(doc));
  doc.previewed = text;
  doc.node.replaceChildren(scroll);
  scroll.scrollTop = top;
  // Live preview is a click away, so its editor loads now and opens at once.
  Promise.all([import("./editor"), import("./live")]).catch(() => {});
}

/** Where a file is, from the followed folder when it is inside it, else from `~`. */
function placeOf(path: string) {
  const root = home();
  const folder = parentOf(path);
  if (root && inside(folder, root)) {
    const rest = relative(folder, root);
    return rest ? `${nameOf(root)}/${rest}` : nameOf(root);
  }
  return shortPath(folder);
}

/** The open file's bar: where it is, its views, and when it changed on disk, what to do. */
function drawHead() {
  const bar = $("files-doc-head");
  const banner = $("files-banner");
  const doc = state.active;
  banner.hidden = !doc?.clash;
  if (!doc) return bar.replaceChildren();
  const views: [Mode, string, string][] = [];
  if (MARKDOWN.test(doc.path)) views.push(["preview", "eye", "Preview"], ["live", "edit", "Live preview"]);
  views.push(["file", "code", "Source"]);
  if (kindOf(doc.path) || doc.mode === "diff") views.push(["diff", "diff", "Changes since the last commit"]);
  hold(
    bar,
    el("span", { className: "where", textContent: placeOf(doc.path), title: shortPath(doc.path) }),
    el("span", { className: "gap" }),
    views.length > 1 && el("div", { className: "segmented small" }, ...views.map(([mode, name, label]) => button(doc.mode === mode ? "on" : "", icon(name), label, () => doc.mode !== mode && switchMode(doc, mode)))),
    doc.mode === "preview" && doc.outline.length > 0 && button("tool", icon("outline"), "Outline", (event) => openOutline(doc, event.currentTarget as HTMLElement)),
    button("tool", icon("outside"), "Open in its own app", () => shared.lent.outside(doc.path)),
  );
  if (!doc.clash) return;
  banner.replaceChildren(
    el("span", { textContent: doc.clash === "conflict" ? "This file changed on disk after you opened it." : "This file changed on disk. What you typed is kept." }),
    button("", "Reload", "Take the file as it is on disk", () => reload(doc, true)),
    button("", "Save mine", "Save over the file on disk", () => saveDoc(true)),
  );
}

function openOutline(doc: Doc, anchor: HTMLElement) {
  menu(anchor, doc.outline.map((heading) => {
    const item = menuItem(heading.text, () => doc.node.querySelector(`#${CSS.escape(heading.id)}`)?.scrollIntoView({ block: "start", behavior: "smooth" }));
    item.style.paddingLeft = `${8 + (heading.level - 1) * 12}px`;
    return item;
  }));
}

/** What scrolls in `doc`'s tab: its editor, or its preview. */
const scrollerOf = (doc: Doc) => doc.editor?.view.scrollDOM ?? doc.node.querySelector<HTMLElement>(".preview");

async function switchMode(doc: Doc, mode: Mode) {
  const was = doc.mode;
  const line = doc.editor ? doc.editor.view.state.doc.lineAt(doc.editor.view.state.selection.main.head).number : null;
  const scroller = scrollerOf(doc);
  const down = scroller ? scroller.scrollTop / Math.max(1, scroller.scrollHeight - scroller.clientHeight) : 0;
  // A comparison is with the file on disk, so what was typed is saved first.
  if (mode === "diff" && doc.dirty && !(await saveDoc())) return;
  if (mode === "preview" || mode === "live") keep("markdown-view", mode);
  await load(doc, mode);
  // An editor goes to the line the cursor was on; to or from a preview, the place is kept by how far down it was.
  if (line && doc.editor && was !== "preview") return doc.editor.goTo(line);
  const now = scrollerOf(doc);
  if (now) now.scrollTop = down * (now.scrollHeight - now.clientHeight);
}

/** Saves the open file, after any save under way, unless it changed on disk since it was opened; `force` saves over that. */
export function saveDoc(force = false): Promise<boolean> {
  const doc = state.active;
  if (!doc?.editor || !doc.writable || doc.mode === "preview") return Promise.resolve(false);
  const saved = doc.saving.then(() => save(doc, force));
  doc.saving = saved;
  return saved;
}

async function save(doc: Doc, force: boolean) {
  if (!doc.editor || (!doc.dirty && !force)) return false;
  const text = doc.editor.text();
  try {
    const reply = await files("write", { path: doc.path, text, opened: doc.stamp, force });
    if (reply.conflict) {
      doc.clash = "conflict";
      drawHead();
      return false;
    }
    doc.stamp = reply.file?.stamp ?? null;
    doc.clash = null;
    // What was typed while the save was on its way stays unsaved.
    if (doc.editor?.text() === text) doc.editor.saved();
    drawHead();
    return true;
  } catch (error) {
    shared.lent.toast((error as Error).message);
    return false;
  }
}

/** Notices a change made on disk to the open file: an unchanged view takes it, one with typing in it says so. */
async function checkDoc(doc: Doc) {
  await doc.loading;
  const now = (await files("stat", { paths: [doc.path] }).catch(() => null))?.stamps?.[0] ?? null;
  if (state.active !== doc || same(now, doc.stamp)) return;
  if (unsaved(doc.path)) {
    if (doc.clash) return;
    doc.clash = "changed";
    drawHead();
  } else if (now) await reload(doc, false);
}

/** Takes the file as it is on disk, keeping the reader's place; `discard` lets go of what was typed. */
async function reload(doc: Doc, discard: boolean) {
  if (discard) {
    state.drafts.delete(doc.path);
    doc.dirty = false;
  }
  doc.clash = null;
  if (doc.mode !== "file" || !doc.editor || discard) {
    const top = doc.node.querySelector(".cm-scroller")?.scrollTop;
    await load(doc, doc.mode);
    const scroller = doc.node.querySelector(".cm-scroller");
    if (scroller && top !== undefined) scroller.scrollTop = top;
    return;
  }
  const file = (await files("read", { path: doc.path }).catch(() => null))?.file;
  // Typing begun meanwhile is kept; the next look says the file changed.
  if (file?.text === undefined || state.active !== doc || doc.dirty || !doc.editor) return;
  doc.stamp = file.stamp;
  doc.editor.replace(file.text);
  drawHead();
}

// Looking again

/** Asks again for what shows: the unfolded folders, and whether the open file changed. */
export async function refreshFiles() {
  const root = home();
  const work: Promise<unknown>[] = [];
  if (state.stale) drawTree();
  if (root && !state.query && !$("files-section").classList.contains("file-only")) work.push(listFolders([root, ...(state.open.get(root) ?? [])]));
  if (state.active) work.push(checkDoc(state.active));
  await Promise.all(work);
}

/** A new folder to follow: its tree as it was left, and what the filter found goes. */
export function filesFollow() {
  state.names = null;
  if (state.query) filter();
  else drawTree();
}

/** The changes colour the tree and say which files can be compared. */
export function filesChanged() {
  if ($("files-section").hidden) {
    state.stale = true;
    return;
  }
  if (!state.query) drawTree();
  drawHead();
}

export function setupFiles() {
  // A preview draws in the theme's colours, its diagrams too, so a new look draws it again where it was.
  watch(() => {
    for (const doc of state.docs) if (doc.mode === "preview" && doc.previewed !== undefined) preview(doc, doc.previewed, true);
  });
  const input = $("files-filter");
  input.addEventListener("input", () => {
    state.query = input.value.trim();
    filter();
  });
  input.addEventListener("keydown", (event) => {
    if (event.key === "Escape") {
      event.stopPropagation();
      input.value = state.query = "";
      filter();
      input.blur();
    } else if (event.key === "Enter") {
      event.preventDefault();
      $("files-tree").querySelector<HTMLElement>(".found-name.on, .found-line")?.click();
    } else if ((event.key === "ArrowDown" || event.key === "ArrowUp") && !state.query.startsWith("?")) {
      event.preventDefault();
      choose(event.key === "ArrowDown" ? 1 : -1);
    }
  });
  rowKeys($("files-tree"));
  $("files-tree-toggle").addEventListener("click", toggleTree);
  $("files-fold").addEventListener("click", () => {
    state.open.set(home(), new Set());
    drawTree();
  });
  new ResizeObserver(layout).observe($("files-section"));
  drawTabs();
}
