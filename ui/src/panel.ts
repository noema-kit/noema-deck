// What the side panel's parts share: the page's helpers lent to them, the
// folder the panel follows, and small helpers for paths, changes and menus.
// The panel is `side.ts`; its parts are `changes.ts` and `browse.ts`.

import { el } from "./dom";
import type { Change, ChangeKind, Changes, FilesReply, SessionKey } from "./types";

/** What the page lends the panel. */
export interface SideLent {
  files(command: string, args: object): Promise<FilesReply>;
  toast(message: string, action?: { label: string; act: () => unknown }): void;
  icon(name: string): SVGElement;
  /** Brings the terminal into view, where the panel lives. */
  showTerminal(): void;
  /** Gives the keys back to the active pane. */
  focusPane(): void;
  /** Opens a file, folder or web address in its own app, as the Finder would. */
  outside(path: string): Promise<unknown>;
  /** What the active pane works in now: a shell's folder moves as it changes folder. */
  context(): Promise<Context | null>;
  /** The active pane's own number, or null with none. */
  activePane(): number | null;
  /** Sends `text` to the chat of the session the panel follows. False where it follows none that runs as one. */
  say(text: string): boolean;
  /** The ports the active pane serves, lowest first. */
  served(): Promise<number[]>;
}

/** What the panel follows: the folder a pane works in, and for an agent's pane, its session. */
export interface Context {
  root: string;
  session: SessionKey | null;
  /** Whether another program opened it, so Git runs there only once the person asks. */
  quiet?: boolean;
}

/** What the parts share while the page runs. */
export const shared = {
  lent: null as unknown as SideLent,
  context: null as Context | null,
  /** The uncommitted changes of the followed folder's repository, which colour the tree. */
  changes: null as Changes | null,
};

const heard: (() => void)[] = [];

/** Calls `listener` whenever the followed folder's uncommitted changes change. */
export const onChanges = (listener: () => void) => heard.push(listener);

/** Takes the followed folder's uncommitted changes, and tells whoever draws by them. */
export function setChanges(changes: Changes | null) {
  if (same(changes, shared.changes)) return;
  shared.changes = changes;
  for (const listener of heard) listener();
}

export const files = (command: string, args: object) => shared.lent.files(command, args);
export const icon = (name: string) => shared.lent.icon(name);

/** Whether two values hold the same data. */
export const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

// Paths

export const slash = (path: string) => path.replace(/\/+$/, "") || "/";
export const nameOf = (path: string) => slash(path).split("/").pop() || path;
export const parentOf = (path: string) => slash(path).replace(/\/[^/]*$/, "") || "/";
export const inside = (path: string, folder: string) => path === folder || path.startsWith(folder === "/" ? "/" : `${slash(folder)}/`);
/** Where `path` lies from `root`, or null when it is `root` itself or outside it. */
export const relative = (path: string, root?: string | null) => (root && inside(path, root) && path !== root ? path.slice(slash(root).length + 1) : null);
/** A path as the person reads it, from `~`. */
export const shortPath = (path: string) => path.replace(/^\/Users\/[^/]+/, "~");

/** How well `name` matches `query`, its letters in order, or -1. Earlier, closer and in the file's own name counts for more. */
export function score(name: string, query: string) {
  const lower = name.toLowerCase();
  const base = lower.lastIndexOf("/") + 1;
  let at = 0;
  let total = 0;
  let last = -2;
  for (const letter of query) {
    const found = lower.indexOf(letter, at);
    if (found < 0) return -1;
    total += (found === last + 1 ? 3 : 1) + (found >= base ? 2 : 0);
    last = found;
    at = found + 1;
  }
  return total - name.length / 100;
}

/** `%XX` in a link turned back into what it stands for, or the text as written when it is not such. */
export const decode = (text: string) => {
  try {
    return decodeURIComponent(text);
  } catch {
    return text;
  }
};

// Changes

const LETTERS: Record<ChangeKind, string> = { modified: "M", added: "A", deleted: "D", renamed: "R", untracked: "U", conflicted: "!" };

/** A change's letter, as Git's short status writes its kind. */
export const letter = (kind: ChangeKind) => el("span", { className: "letter", textContent: LETTERS[kind] });

/** The lines a change added and removed, as `+3 −1`. */
export function counts(added: number | null, removed: number | null) {
  const made = el("span", { className: "counts" });
  if (added) made.append(el("span", { className: "plus", textContent: `+${added}` }));
  if (removed) made.append(el("span", { className: "minus", textContent: `−${removed}` }));
  return made;
}

/** A changed file's letter, name, folder and counts, as a row shows them. */
export function describe(change: Change) {
  const folder = change.path.includes("/") ? parentOf(change.path) : "";
  return [letter(change.kind), el("span", { className: "name", textContent: nameOf(change.path) }), el("span", { className: "folder", textContent: folder }), counts(change.added, change.removed)];
}

// Rows and menus

/** A line of muted text in a list. */
export function note(text: string, depth = 0) {
  const row = el("li", { className: "side-note", textContent: text });
  row.style.setProperty("--depth", String(depth));
  return row;
}

/** A quiet notice that fills an empty list. */
export const empty = (title: string, said: string) => el("li", { className: "side-empty" }, el("p", { className: "lead", textContent: title }), el("p", { textContent: said }));

/**
 * Lets the keys reach `list`'s rows, which `rows` selects: Tab stops at the
 * list, the arrows move between its rows, and Return or Space opens one, as
 * a click does. Each row is made with a `tabIndex` of -1.
 */
export function rowKeys(list: HTMLElement, rows = ".side-row") {
  list.tabIndex = 0;
  list.addEventListener("keydown", (event) => {
    const all = [...list.querySelectorAll<HTMLElement>(rows)];
    const at = all.indexOf(event.target as HTMLElement);
    if (event.target !== list && at < 0) return;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") all[Math.max(0, Math.min(all.length - 1, at + (event.key === "ArrowDown" ? 1 : -1)))]?.focus();
    else if ((event.key === "Enter" || event.key === " ") && at >= 0) all[at].click();
    else return;
    event.preventDefault();
  });
}

let shut: (() => void) | null = null; // Closes the menu that is open, and lets go of the keys it took.
/** Closes the menu that is open, if one is. */
export const closeMenu = () => shut?.();

/**
 * Opens a small menu under `anchor`, or at a point, with `items`, in place
 * of one that is open. The keys go to its first item, and back where they
 * were when it closes on a choice, a click elsewhere or Escape.
 */
export function menu(anchor: HTMLElement, items: (HTMLElement | null)[], point?: { x: number; y: number }) {
  shut?.();
  const before = document.activeElement as HTMLElement | null;
  const box = el("div", { className: "side-menu menu", role: "menu" }, ...items.filter((item): item is HTMLElement => item !== null));
  document.body.append(box);
  const at = anchor.getBoundingClientRect();
  const [left, top] = point ? [point.x, point.y] : [at.left, at.bottom + 4];
  box.style.left = `${Math.max(8, Math.min(left, innerWidth - box.offsetWidth - 8))}px`;
  box.style.top = `${Math.max(8, Math.min(top, innerHeight - box.offsetHeight - 8))}px`;
  const close = (event?: Event) => {
    if (event && box.contains(event.target as Node) && !(event.target as HTMLElement).closest("[role^=menuitem]")) return;
    box.remove();
    document.removeEventListener("pointerdown", away, true);
    document.removeEventListener("keydown", keys, true);
    shut = null;
    before?.focus?.();
  };
  shut = () => close();
  const away = (event: Event) => !box.contains(event.target as Node) && event.target !== anchor && close();
  const keys = (event: KeyboardEvent) => {
    const choices = [...box.querySelectorAll<HTMLElement>("[role^=menuitem]")];
    const at = choices.indexOf(document.activeElement as HTMLElement);
    if (event.key === "Escape") close();
    else if (event.key === "ArrowDown" || event.key === "ArrowUp") choices[(at + (event.key === "ArrowDown" ? 1 : choices.length - 1)) % choices.length]?.focus();
    else return;
    event.preventDefault();
    event.stopPropagation();
  };
  box.addEventListener("click", close);
  box.querySelector<HTMLElement>("[role^=menuitem]")?.focus();
  setTimeout(() => {
    // One that closed already takes nothing.
    if (!box.isConnected) return;
    document.addEventListener("pointerdown", away, true);
    document.addEventListener("keydown", keys, true);
  });
  return box;
}

/** A menu item: a choice, checked when `on`. */
export function menuItem(label: string, act: () => unknown, options: { on?: boolean; hint?: string; title?: string } = {}) {
  const item = el("button", { type: "button", className: "item", title: options.title ?? "" });
  item.setAttribute("role", options.on === undefined ? "menuitem" : "menuitemcheckbox");
  if (options.on !== undefined) item.setAttribute("aria-checked", String(options.on));
  item.append(el("span", { className: "menu-check", textContent: options.on ? "✓" : "" }), el("span", { className: "label", textContent: label }));
  if (options.hint) item.append(el("span", { className: "hint", textContent: options.hint }));
  item.addEventListener("click", () => act());
  return item;
}

export const menuHeading = (text: string) => el("div", { className: "heading", textContent: text });
/** A line between two groups of a menu's items. */
export const menuRule = () => el("hr");
/** Copies `text`, and says so. */
export const copy = (text: string) => navigator.clipboard?.writeText(text).then(() => shared.lent.toast(`Copied ${text}`));

/** What a right click on a file or folder offers: opening it, finding it, and copying where it is. */
export function fileMenu(row: HTMLElement, path: string, event: MouseEvent, open?: () => unknown) {
  event.preventDefault();
  const within = relative(path, shared.context?.root);
  menu(row, [
    open ? menuItem("Open", open) : null,
    menuItem("Open in its app", () => shared.lent.outside(path)),
    menuItem("Show in Finder", () => shared.lent.outside(parentOf(path))),
    menuItem("Copy path", () => copy(path)),
    within ? menuItem("Copy relative path", () => copy(within)) : null,
  ], { x: event.clientX, y: event.clientY });
}
