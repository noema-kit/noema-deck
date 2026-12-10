// How the open panes tile: groups of tabs side by side or one above another,
// each showing the tab in front, and the page built for them.

import { look } from "../settings/theme";
import { $, button, dragging, el } from "../shared/dom";
import type { Direction } from "../shared/types";
import { sectionShown } from "../side/side";
import { reopens } from "./dress";
import { icon } from "./icons";
import { renderList } from "./list";
import { openShell, sideFor } from "./panes";
import { remember, rememberSoon } from "./restore";
import { newTabMenu } from "./starter";
import { type Pane, panes, shown, state, type TermPane } from "./state";
import { drawers } from "./terminal";

/** A tiling: one part, or a split of tilings side by side ("row") or one above another ("column"). */
export type Tiling<Part> = Part | { dir: Direction; items: Tiling<Part>[]; sizes: number[] };
/**
 * How the open panes tile. Each place on screen holds a group of tabs, of
 * which the one in front shows. A split turns into a group in place, and
 * back, so each says what the other holds.
 */
export type Leaf = { tabs: Pane[]; front: Pane; box?: Box; dir?: undefined; items?: undefined; sizes?: undefined };
type Split = { tabs?: undefined; front?: undefined; box?: undefined; dir: Direction; items: Tile[]; sizes: number[] };
export type Tile = Leaf | Split;
/** A group on the page: its box, its tabs, the empty part of its strip, where the strip shows the front tab's tools, and its end, which holds the window's own at the top right. */
type Box = { node: HTMLElement; tabs: HTMLElement; gap: HTMLElement; slot: HTMLElement; end: HTMLElement };

let built = ""; // The layout now on the page, as text, so an unchanged one is not built again.
let framed = ""; // Its splits and groups, without their tabs, so groups that only change tabs are kept.

/** The groups of the layout, in reading order. */
export const groups = (node: Tile | null): Leaf[] => (!node ? [] : node.tabs ? [node] : node.items.flatMap(groups));

/** The group holding `pane`, with the split it sits in and its place there. */
export function leafOf(pane: Pane | null, node: Tile | null = state.layout, parent: Split | null = null, index = 0): { leaf: Leaf; parent: Split | null; index: number } | null {
  if (!node || !pane) return null;
  if (node.tabs) return node.tabs.includes(pane) ? { leaf: node, parent, index } : null;
  for (const [at, item] of node.items.entries()) {
    const found = leafOf(pane, item, node, at);
    if (found) return found;
  }
  return null;
}

/** Makes a part of the layout hold what `now` does, in place, so the split around it need not know. */
function become(part: Tile, now: Tile) {
  for (const name of Object.keys(part)) delete (part as Record<string, unknown>)[name];
  Object.assign(part, now);
}

/**
 * Puts `pane` on screen: as a tab of `target`'s group, by default the active
 * pane's, after the tab in front or at place `at`; or in a group of its own
 * beside that group ("row") or below it ("column"), or `before` it, to the
 * left or above.
 */
export function place(pane: Pane, how: Direction | "tab" = "tab", before = false, target: Pane | null = state.active, at?: number) {
  if (leafOf(pane)) return;
  const own: Leaf = { tabs: [pane], front: pane };
  const spot = leafOf(target) ?? leafOf(groups(state.layout)[0]?.front ?? null);
  if (!spot) {
    state.layout = own;
    return;
  }
  const { leaf, parent, index } = spot;
  if (how === "tab") {
    leaf.tabs.splice(at ?? leaf.tabs.indexOf(leaf.front) + 1, 0, pane);
    leaf.front = pane;
  } else if (parent?.dir === how) {
    const half = parent.sizes[index] / 2;
    parent.items.splice(before ? index : index + 1, 0, own);
    parent.sizes.splice(index, 1, half, half);
  } else {
    // The group becomes a split of itself and the new one.
    const old: Leaf = { tabs: leaf.tabs, front: leaf.front };
    become(leaf, { dir: how, items: before ? [own, old] : [old, own], sizes: [1, 1] });
  }
}

/**
 * Takes `pane` out of its group. The tab after it comes to the front, as in
 * a browser. A group left empty goes, and a split left with one part becomes
 * that part.
 */
export function unplace(pane: Pane) {
  const found = leafOf(pane);
  if (!found) return;
  const { leaf, parent, index } = found;
  const at = leaf.tabs.indexOf(pane);
  leaf.tabs.splice(at, 1);
  if (leaf.tabs.length) {
    if (leaf.front === pane) leaf.front = leaf.tabs[Math.min(at, leaf.tabs.length - 1)];
    return;
  }
  if (!parent) {
    state.layout = null;
    return;
  }
  parent.items.splice(index, 1);
  parent.sizes.splice(index, 1);
  if (parent.items.length === 1) become(parent, parent.items[0]);
}

/** Builds the page for a part of the layout. */
function build(node: Tile): HTMLElement {
  if (node.tabs) return groupBox(node);
  const box = el("div", { className: `split ${node.dir}` });
  node.items.forEach((item, at) => {
    if (at) box.append(divider(node, at - 1));
    const part = build(item);
    part.style.flex = `${node.sizes[at]} 1 0`;
    box.append(part);
  });
  return box;
}

/**
 * The page for a group: a strip with its tabs, a button for one more and the
 * tools of the tab in front, then its terminals, of which the one in front
 * shows. The group at the top right also holds the window's own tools.
 */
function groupBox(leaf: Leaf) {
  // One more tab for this group: a shell or a new session, from a menu.
  const add = button("add", icon("add"), "New shell or session", () => {
    state.active = leaf.front;
    newTabMenu(add);
  });
  add.setAttribute("aria-haspopup", "menu");
  const tabs = el("div", { className: "tabs" }, ...leaf.tabs.map((pane) => pane.tab));
  tabs.setAttribute("role", "tablist");
  // A wheel that turns down moves a full strip along, as in a browser; one that turns sideways moves it by itself.
  tabs.addEventListener("wheel", (event) => !event.deltaX && (tabs.scrollLeft += event.deltaY), { passive: true });
  const gap = el("span", { className: "gap" });
  const slot = el("span", { className: "slot" });
  const end = el("span", { className: "end" });
  const strip = el("header", { className: "strip" }, tabs, add, gap, slot, end);
  const node = el("div", { className: "group" }, strip, ...leaf.tabs.map((pane) => pane.node));
  leaf.box = { node, tabs, gap, slot, end };
  return node;
}

/**
 * Gives a group already on the page the tabs it holds now. Only a terminal
 * that comes from another group moves: WebKit styles a moved one again from
 * scratch, as it does one that shows again.
 */
function refill(leaf: Leaf) {
  const box = leaf.box!;
  box.tabs.replaceChildren(...leaf.tabs.map((pane) => pane.tab));
  for (const pane of box.node.querySelectorAll(":scope > .pane")) if (!leaf.tabs.some((tab) => tab.node === pane)) pane.remove();
  for (const pane of leaf.tabs) if (pane.node.parentElement !== box.node) box.node.append(pane.node);
}

/**
 * The window's own tools, once, at the right of the top strip, as in Claude's
 * desktop app: the side panel's sections for the active pane, and the splits
 * of its group.
 */
const sides = {
  changes: button("side-tool", icon("changes"), "Changes", () => state.active && sideFor(state.active, "changes")),
  files: button("side-tool", icon("folder"), "Files", () => state.active && sideFor(state.active, "files")),
  web: button("side-tool", icon("web"), "Web", () => state.active && sideFor(state.active, "web")),
};
sides.changes.dataset.action = "changes";
sides.files.dataset.action = "files";
const splits = [button("split", icon("right"), "Split right with a shell", () => openShell(undefined, "row")), button("split", icon("down"), "Split down with a shell", () => openShell(undefined, "column"))];
splits[0].dataset.action = "split_right";
splits[1].dataset.action = "split_down";
const windowTools = el("span", { className: "window-tools" }, el("i", { className: "rule" }), ...Object.values(sides), el("i", { className: "rule split" }), ...splits);

/** Brings a tab into sight in its row, which scrolls once it is full. */
export function reveal(tab: HTMLElement) {
  const row = tab.parentElement;
  if (!row) return;
  const [at, within] = [tab.getBoundingClientRect(), row.getBoundingClientRect()];
  // Its start comes first: a tab wider than its row shows where its name begins.
  row.scrollLeft += at.left < within.left || at.width > within.width ? at.left - within.left : Math.max(0, at.right - within.right);
}

/** The edge between two parts of a split, which drags to share the room between them. */
function divider(node: Split, at: number) {
  const handle = el("div", { className: "divider", title: "Drag to resize" });
  handle.setAttribute("role", "separator");
  const beside = () => [handle.previousElementSibling, handle.nextElementSibling] as HTMLElement[];
  const share = (fraction: number) => {
    const total = node.sizes[at] + node.sizes[at + 1];
    node.sizes[at] = total * fraction;
    node.sizes[at + 1] = total * (1 - fraction);
    beside().forEach((part, side) => (part.style.flex = `${node.sizes[at + side]} 1 0`));
    rememberSoon();
  };
  dragging(handle, (event) => {
    const [before, after] = beside().map((part) => part.getBoundingClientRect());
    const row = node.dir === "row";
    const [start, end] = row ? [before.left, after.right] : [before.top, after.bottom];
    const fraction = ((row ? event.clientX : event.clientY) - start) / (end - start);
    share(Math.min(0.9, Math.max(0.1, fraction)));
  });
  handle.addEventListener("dblclick", () => share(0.5));
  return handle;
}

/**
 * The layout as text naming each group's tabs, which says whether the page
 * must be built again. Which tab is in front is not part of it: bringing
 * another forward only shows and hides.
 */
const shape = (node: Tile | null, tabs = true): string =>
  !node ? "" : node.tabs ? `[${tabs ? node.tabs.map((pane) => pane.serial).join(" ") : ""}]` : `${node.dir}(${node.items.map((item) => shape(item, tabs)).join(",")})`;

/** Puts the groups on screen as the layout tiles them, each showing the tab in front, and keeps the rest running behind it. */
export function arrange() {
  // A pane in no group, as one a failed layout left out, becomes a tab of the first, unless it runs in the background.
  for (const pane of panes) if (!leafOf(pane) && !pane.away) place(pane, "tab", false, null);
  const all = groups(state.layout);
  shown.splice(0, shown.length, ...all.map((group) => group.front));
  const now = shape(state.layout);
  if (now !== built) {
    built = now;
    // A chat moved to another group or given another size keeps the row it showed at the top, which WebKit does not.
    const held = (panes as TermPane[]).map((pane) => pane.chat?.hold());
    const frame = shape(state.layout, false);
    const boxes = [...$("shell").querySelectorAll(".group")];
    if (frame === framed && all.length === boxes.length && all.every((group, at) => group.box?.node === boxes[at])) all.forEach(refill);
    else {
      framed = frame;
      // The new groups take their tabs and terminals out of the old ones, which then go.
      const old = [...$("shell").querySelectorAll(":scope > .split, :scope > .group")];
      if (state.layout) {
        const root = build(state.layout);
        root.style.flex = "1 1 0";
        $("shell").append(root);
      }
      for (const box of old) box.remove();
    }
    const back = () => held.forEach((restore) => restore?.());
    back();
    // Rows the new width wraps again settle once laid out.
    requestAnimationFrame(back);
  }
  for (const group of all) {
    group.box!.node.classList.toggle("active", group.tabs.includes(state.active!) && all.length > 1);
    if (group.box!.slot.firstChild !== group.front.tools) group.box!.slot.replaceChildren(group.front.tools);
    for (const pane of group.tabs) {
      const front = pane === group.front;
      pane.node.hidden = !front;
      pane.tab.classList.toggle("front", front);
      pane.tab.setAttribute("aria-selected", String(front));
    }
  }
  for (const pane of panes) {
    const kept = reopens(pane); // Its agent kept the other mode's colours, and can start again in its own for this one.
    pane.again.hidden = !pane.ended && !kept;
    pane.again.title = kept ? `Reopen in the agent's own ${look.mode} colours` : "Run again";
    pane.again.setAttribute("aria-label", pane.again.title);
  }
  // The side panel shows this machine's files, and a host's are not on it.
  for (const side of Object.values(sides)) side.hidden = Boolean(state.active?.host);
  $("shell-empty").hidden = shown.length > 0;
  if (state.view === "shell") {
    // The strips along the top stand in for a title bar: their empty part
    // drags the window, and the one at the left makes room for the window's
    // buttons while the list is hidden.
    const edge = $("shell").getBoundingClientRect();
    for (const { box, front } of all) {
      const at = box!.node.getBoundingClientRect();
      const top = at.top - edge.top < 2;
      box!.gap.toggleAttribute("data-tauri-drag-region", top);
      box!.node.classList.toggle("corner", top && at.left - edge.left < 2);
      if (top && edge.right - at.right < 2 && windowTools.parentElement !== box!.end) box!.end.append(windowTools);
      reveal(front.tab);
    }
    for (const pane of shown) pane.face.fit();
    drawers();
    // The pane takes the keys, unless they are being typed somewhere else: in
    // a field outside the panes, in the active pane's own, or on a sheet. A
    // terminal or a chat left behind gives them up, as a terminal types into
    // a field too.
    const on = document.activeElement;
    const owner = on?.closest(".pane");
    const typing = on?.matches("input, select, textarea, [contenteditable]") && (!owner || owner === state.active?.node);
    const elsewhere = typing || ["settings", "picker", "starter", "namer", "connect"].some((id) => !$(id).hidden);
    if (!elsewhere) state.active?.face.focus();
  }
  renderList();
  remember();
}

/** Lights the side buttons while their section shows, which is for the active pane. */
export function markSides() {
  for (const section of ["changes", "files", "web"] as const) sides[section].classList.toggle("on", sectionShown(section));
}
document.addEventListener("deck-side", markSides);
