// The side panel beside the terminal, as in Claude's and Codex's desktop
// apps: Changes, every change of the repository the active pane works in,
// and Files, its folder's tree and the files open in tabs. Either shows alone
// or both one above the other, and either can fill the window. Web, the pages
// the active pane serves, shows on its own. The panel follows the active
// pane, and asks the core again every few seconds while it shows;
// `changes.ts`, `browse.ts` and `web.ts` draw the parts.

import { closeDoc, filesChanged, filesFollow, focusFilter, openFile, refreshFiles, setupFiles } from "./browse";
import { changesFollow, refreshChanges, setupChanges } from "./changes";
import { $, dragging, keep, kept } from "./dom";
import { type Context, files, inside, onChanges, parentOf, same, setChanges, shared, type SideLent } from "./panel";
import { look, watch } from "./theme";
import { refreshWeb, setupWeb, showPage } from "./web";

export { focusFilter, saveDoc } from "./browse";

type Section = "changes" | "files" | "web";
const SECTIONS = ["changes", "files", "web"] as const;

/** Milliseconds between the panel's looks while it shows. The self-test shortens it. */
export const sideTiming = { every: 2500 };
const WIDTHS = [320, 560, 1400]; // The narrowest, usual and widest the panel is dragged to.

const state = {
  sections: new Set<Section>(),
  wide: null as Section | null, // A section filling the window, in place of the terminal.
  split: 0.5, // The share of the panel's height the Changes section takes when both show.
  timer: 0,
  pinned: false, // Whether the panel keeps to a folder a file was opened from, rather than the active pane's.
  pinnedFor: null as number | null, // The pane active then; choosing another lets the panel follow again.
};
const expanded = new Map<string, string>(); // Folders written from `~`, in full.

const sectionsIn = (text: string | null) => (text ?? "").split(",").filter((name): name is Section => (SECTIONS as readonly string[]).includes(name));

// Showing the panel

export const sectionShown = (section: Section) => state.sections.has(section);

/** Draws the panel as its sections are: which show, one above the other, and whether one fills the window. */
function arrange() {
  const shown = state.sections.size > 0;
  document.body.classList.toggle("sided", shown);
  document.body.classList.toggle("side-wide", shown && state.wide !== null);
  $("side").hidden = !shown;
  for (const section of SECTIONS) {
    $(`${section}-section`).hidden = !(state.sections.has(section) && (state.wide === null || state.wide === section));
    $(`${section}-wide`).classList.toggle("on", state.wide === section);
  }
  $("side-split").hidden = !(state.sections.has("changes") && state.sections.has("files")) || state.wide !== null;
  placeSplit();
  document.dispatchEvent(new CustomEvent("deck-side"));
  keep("side", [...state.sections].join(",") || "hidden");
  if (shown) keep("side-last", [...state.sections].join(","));
  clearInterval(state.timer);
  if (!shown) return;
  state.timer = window.setInterval(refresh, sideTiming.every);
  refresh();
}

/** Shares the panel's height between its sections as the line between them was dragged. */
function placeSplit() {
  const both = !$("side-split").hidden;
  $("changes-section").style.flex = both ? `${state.split} 1 0` : "";
  $("files-section").style.flex = both ? `${1 - state.split} 1 0` : "";
}

/** Shows or hides `section`, bringing the terminal into view to show it. Keys in a section it hides go back to the pane. */
export function showSection(section: Section, shown: boolean) {
  const held = $(`${section}-section`).contains(document.activeElement);
  if (shown) {
    shared.lent.showTerminal();
    // Web shows on its own, and the others in its place.
    for (const other of state.sections) if ((other === "web") !== (section === "web")) state.sections.delete(other);
    state.sections.add(section);
  } else state.sections.delete(section);
  if (state.wide && !state.sections.has(state.wide)) state.wide = null;
  arrange();
  if (!shown && held) shared.lent.focusPane();
}

/** Shows `section`, or hides it when it already shows. */
export const toggleSection = (section: Section) => showSection(section, !state.sections.has(section));

/** Hides the whole panel, or shows it as it was last. */
export function toggleSide() {
  if (state.sections.size) {
    const held = $("side").contains(document.activeElement);
    state.sections.clear();
    state.wide = null;
    arrange();
    if (held) shared.lent.focusPane();
    return;
  }
  const last = sectionsIn(kept("side-last"));
  for (const section of last.length ? last : (["files"] as const)) state.sections.add(section);
  shared.lent.showTerminal();
  arrange();
}

/** Lets `section` fill the window in place of the terminal, or puts it back beside it. */
function widen(section: Section) {
  state.wide = state.wide === section ? null : section;
  arrange();
}

/**
 * What a shortcut does while the keys are in the panel: `undefined` when they
 * are not, `null` to leave the key to an editor there, else what to do. ⌘F
 * finds in an editor, or else puts the keys in the Files filter; ⌘W closes
 * the file in front, or else the section.
 */
export function sideKey(target: Element | null, action: string | null): (() => unknown) | null | undefined {
  const section = target?.closest?.<HTMLElement>(".side-section");
  if (!section) return undefined;
  const name = section.id.replace("-section", "") as Section;
  // In the panel, searching finds in what it shows, as finding does.
  if (action === "find" || action === "search") return target!.closest(".cm-editor") ? null : name === "files" ? focusFilter : undefined;
  if (action === "close_pane") return () => (name === "files" && closeDoc()) || showSection(name, false);
  return undefined;
}

/** Shows the page at `address` in the Web section. */
export function openPage(address: string) {
  showSection("web", true);
  showPage(address);
}

/** Whether the keys are in one of the panel's editors, which keeps Escape for its own find bar. */
export const inEditor = (node: Element | null) => Boolean(node?.closest?.("#side .cm-editor"));

// Following the active pane

let following = 0; // Counts the folders asked to follow, so only the latest is followed.

/**
 * Follows the folder a pane works in, or one a file was opened from. A
 * `quiet` folder, opened from another program, runs no Git until the person
 * asks, as a repository's own settings can name commands Git runs.
 */
export async function followContext(context: Context | null, pinned = false) {
  if (!context) return;
  const turn = ++following;
  // A session's folder comes as written, from `~`; the core says where that is.
  if (context.root.startsWith("~")) {
    const root = expanded.get(context.root) ?? (await files("list", { folders: [context.root] }).catch(() => null))?.folders?.[0]?.folder;
    if (!root || turn !== following) return;
    expanded.set(context.root, root);
    context = { ...context, root };
  }
  state.pinned = pinned;
  if (pinned) state.pinnedFor = shared.lent.activePane();
  if (same(context, shared.context)) return;
  shared.context = context;
  setChanges(null);
  changesFollow();
  filesFollow();
  if (state.sections.size) refresh();
}

/** Lets the panel run Git in a folder opened from another program. */
export function trustContext() {
  if (!shared.context?.quiet) return;
  shared.context = { ...shared.context, quiet: false };
  refresh();
}

let looking = false; // Whether a look is under way.
let again = false; // Whether another was asked for meanwhile.

/** Asks again for what shows. One look at a time; one asked for meanwhile follows it. */
async function refresh() {
  if (looking) return void (again = true);
  looking = true;
  try {
    await lookAgain();
  } finally {
    looking = false;
  }
  if (again) {
    again = false;
    refresh();
  }
}

async function lookAgain() {
  if (!state.sections.size || document.hidden) return;
  // A file opened from elsewhere keeps its own folder until another pane is chosen.
  if (state.pinned && shared.lent.activePane() !== state.pinnedFor) state.pinned = false;
  if (!state.pinned) {
    const context = await shared.lent.context();
    // A file opened from elsewhere meanwhile holds the panel to its own folder.
    if (!state.pinned) await followContext(context);
  }
  const [coloured] = await Promise.all([state.sections.has("changes") && refreshChanges(), state.sections.has("files") && refreshFiles(), state.sections.has("web") && refreshWeb()]);
  // The tree is coloured by the uncommitted changes, which Changes reads only while it compares those.
  const context = shared.context;
  if (coloured || !state.sections.has("files") || !context || context.quiet) return;
  const reply = await files("changes", { folder: context.root, session: null }).catch(() => null);
  if (reply && context === shared.context) setChanges(reply.changes ?? null);
}

// Opening what other programs and links ask for

/**
 * Shows a folder's tree, or a file at a line. One outside the followed
 * folder brings the panel to its repository, or, when another program asked
 * for it, to its own folder, quietly.
 */
export async function openTarget(path: string, line: number | null = null, column: number | null = null, outside = false) {
  const listed = (await files("list", { folders: [path] }).catch(() => null))?.folders?.[0];
  if (listed && !listed.missing) {
    await followContext({ root: listed.folder, session: null, quiet: outside }, true);
    return showSection("files", true);
  }
  showSection("files", true);
  if (!shared.context || !inside(path, shared.context.root)) {
    const parent = parentOf(path);
    const found = outside ? null : await files("changes", { folder: parent, session: null }).catch(() => null);
    await followContext({ root: found?.changes?.root ?? parent, session: null, quiet: outside }, true);
  }
  await openFile(path, { line, column });
}

// Colours: the terminal palette, made readable on the editor's ground as VS Code does

function luminance(hex: string) {
  const [r, g, b] = [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16) / 255).map((c) => (c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4));
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

const contrast = (a: string, b: string) => {
  const [x, y] = [luminance(a), luminance(b)].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
};

/** `colour` moved toward `ink` until it reads on `ground`. */
function readable(colour: string | undefined, ground: string, ink: string) {
  const hex = /^#[0-9a-f]{6}$/i;
  if (!colour || !hex.test(colour) || !hex.test(ground) || !hex.test(ink)) return colour ?? "";
  const [from, to] = [colour, ink].map((value) => [1, 3, 5].map((at) => parseInt(value.slice(at, at + 2), 16)));
  for (let share = 0; share <= 1; share += 0.1) {
    const mixed = `#${from.map((value, at) => Math.round(value + (to[at] - value) * share).toString(16).padStart(2, "0")).join("")}`;
    if (contrast(mixed, ground) >= 4.5) return mixed;
  }
  return ink;
}

function paint() {
  const palette = look.terminal?.theme;
  if (!palette) return;
  const styles = getComputedStyle(document.documentElement);
  const ground = styles.getPropertyValue("--surface").trim();
  const ink = styles.getPropertyValue("--ink").trim();
  const roles: Record<string, string | undefined> = {
    keyword: palette.magenta,
    string: palette.green,
    constant: palette.cyan,
    comment: palette.brightBlack,
    function: palette.blue,
    type: palette.yellow,
    tag: palette.red,
  };
  // On the page's root, as chats colour their code too.
  const root = document.documentElement;
  for (const [role, colour] of Object.entries(roles)) root.style.setProperty(`--syntax-${role}`, readable(colour, ground, ink));
  root.style.setProperty("--code-size", `${Math.max(11, (look.terminal?.fontSize ?? 13) - 1)}px`);
  root.style.setProperty("--code-line", String(Math.max(1.4, look.terminal?.lineHeight ?? 1.4)));
}

// Setting up

export function setupSide(given: SideLent) {
  shared.lent = given;
  watch(paint);
  setupChanges({ open: (path, line) => openTarget(path, line ?? null), trust: trustContext });
  setupFiles();
  setupWeb({ served: () => shared.lent.served(), outside: (address) => shared.lent.outside(address) });
  onChanges(filesChanged);
  for (const section of SECTIONS) {
    $(`${section}-close`).addEventListener("click", () => showSection(section, false));
    $(`${section}-wide`).addEventListener("click", () => widen(section));
  }
  document.addEventListener("visibilitychange", () => refresh());

  // The panel's width drags from its left edge, and the line between its
  // sections up and down. Each moves only the layout; the choice is kept on letting go.
  const [least, usual, most] = WIDTHS;
  let width = Number(kept("side-width")) || usual;
  const setWidth = (value: number) => {
    width = Math.round(Math.min(most, Math.max(least, Math.min(innerWidth - 240, value))));
    document.body.style.setProperty("--side", `${width}px`);
  };
  setWidth(width);
  dragging($("side-edge"), (event) => setWidth(innerWidth - event.clientX), () => keep("side-width", width));
  $("side-edge").addEventListener("dblclick", () => (setWidth(usual), keep("side-width", width)));
  state.split = Number(kept("side-split")) || state.split;
  dragging($("side-split"), (event) => {
    const box = $("side").getBoundingClientRect();
    state.split = Math.min(0.85, Math.max(0.15, (event.clientY - box.top) / box.height));
    placeSplit();
  }, () => keep("side-split", state.split.toFixed(3)));
}

/** Shows the sections left showing last time, without bringing the terminal into view. */
export function restoreSide() {
  for (const section of sectionsIn(kept("side"))) state.sections.add(section);
  if (state.sections.size) arrange();
}
