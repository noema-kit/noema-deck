// Carrying a session or a pane: onto a domain to assign it, or into the
// terminal, where the spot it is dropped on says where it opens.

import { $, targetOf } from "../shared/dom";
import type { Direction, DomainId, Session } from "../shared/types";
import { openSession, showPane, type Spot } from "./panes";
import { paneName } from "./sessions";
import { run } from "./snapshot";
import { keyOf, map, type Pane, panes, refOf, state } from "./state";
import { groups } from "./tiling";
import { domainUnder, freeLeft, freeRight, under } from "./views";

type Rect = Pick<DOMRect, "left" | "top" | "right" | "bottom">;

/** What is carried: a session, a pane, or `assignOnly` a session that only a domain takes. */
interface Carried {
  pane?: Pane;
  session?: Session;
  assignOnly?: boolean;
}

/** Where a carry would land: on a domain, or in the terminal, over an area or by a pane. */
interface Drop {
  domain?: DomainId;
  row?: HTMLElement;
  rect?: Rect;
  target?: Pane;
  how?: Direction | "tab";
  before?: boolean;
  at?: number;
}

let carry: { what: Carried; x: number; y: number; moved: boolean; drop: Drop | null } | null = null;
export let carried = 0; // When the last carry ended, so the click that ends it opens nothing.
const EDGE = 0.28; // The share of a pane, from each edge, where a drop splits it.

/** Lets `node` be carried. `what` says what it carries: `{ session }`, `{ pane }`, and `assignOnly` for a domain's own list. */
export function carriable(node: HTMLElement, what: () => Carried) {
  node.addEventListener("pointerdown", (event) => {
    // The empty part of a header along the top drags the window instead. As
    // in Tauri, only the element pressed itself counts, not those around it.
    if (event.button !== 0 || targetOf(event).closest("button, input") || targetOf(event).hasAttribute("data-tauri-drag-region")) return;
    carry = { what: what(), x: event.clientX, y: event.clientY, moved: false, drop: null };
  });
}

const inside = (box: Rect, x: number, y: number) => x >= box.left && x < box.right && y >= box.top && y < box.bottom;

/** Where a carry would land at a screen point, or null where it cannot. */
function dropAt(x: number, y: number): Drop | null {
  const { pane, session, assignOnly } = carry!.what;
  // A domain in the list takes a session in either view.
  const row = session && under(x, y)?.closest<HTMLElement>("#tree .node.domain");
  if (row) return { domain: Number(row.dataset.domain), row };
  // The monitor takes nothing dropped on it.
  if (state.view === "monitor") return null;
  if (state.view === "map") {
    const domain = session ? domainUnder(x, y) : null;
    if (domain !== null) return { domain };
    if (assignOnly || under(x, y) !== $("map")) return null;
    return { rect: { left: freeLeft(), top: 0, right: freeRight(), bottom: innerHeight } };
  }
  const box = $("shell").getBoundingClientRect();
  if (assignOnly || !inside(box, x, y)) return null;
  const group = groups(state.layout).find((item) => inside(item.box!.node.getBoundingClientRect(), x, y));
  if (!group) return { rect: box };
  // The group's other tabs say where it is, as the carried one leaves its place.
  const others = group.tabs.filter((item) => item !== pane);
  const target = others.includes(group.front) ? group.front : others[0];
  if (!target) return null;
  // On the strip, the tab goes between the two the pointer is nearest.
  const strip = group.box!.node.firstElementChild!.getBoundingClientRect();
  if (inside(strip, x, y)) {
    const middles = others.map((item) => item.tab.getBoundingClientRect()).map((tab) => (tab.left + tab.right) / 2);
    const at = middles.filter((middle) => middle < x).length;
    const edge = at < others.length ? others[at].tab.getBoundingClientRect().left : (others.at(-1)!.tab.getBoundingClientRect().right + 2);
    return { target, how: "tab", at, rect: { left: edge - 5, right: edge + 5, top: strip.top + 2, bottom: strip.bottom - 2 } };
  }
  const rect = group.front.node.getBoundingClientRect();
  const [across, down] = [(x - rect.left) / rect.width, (y - rect.top) / rect.height];
  const nearest = Object.entries({ left: across, right: 1 - across, top: down, bottom: 1 - down }).sort((p, q) => p[1] - q[1])[0];
  // The middle makes it a tab of the group, which it may already be.
  if (nearest[1] > EDGE) return others.length < group.tabs.length ? null : { target, how: "tab", rect };
  const side = nearest[0] as "left" | "right" | "top" | "bottom";
  const how = side === "left" || side === "right" ? "row" : "column";
  const before = side === "left" || side === "top";
  const half = {
    left: { ...rect.toJSON(), right: rect.left + rect.width / 2 },
    right: { ...rect.toJSON(), left: rect.left + rect.width / 2 },
    top: { ...rect.toJSON(), bottom: rect.top + rect.height / 2 },
    bottom: { ...rect.toJSON(), top: rect.top + rect.height / 2 },
  }[side];
  return { target, how, before, rect: half };
}

/** Outlines where a carry would land. */
function outline(drop: Drop | null) {
  const box = $("drop");
  const appearing = box.hidden;
  box.hidden = !drop?.rect;
  map.mark({ drop: drop?.domain ?? null });
  for (const row of document.querySelectorAll("#tree .target")) row.classList.remove("target");
  drop?.row?.classList.add("target");
  if (!drop?.rect) return;
  // It glides between spots, but appears where it is.
  box.style.transition = appearing ? "none" : "";
  const { left, top, right, bottom } = drop.rect;
  Object.assign(box.style, { left: `${left + 4}px`, top: `${top + 4}px`, width: `${right - left - 8}px`, height: `${bottom - top - 8}px` });
}

document.addEventListener("pointermove", (event) => {
  if (!carry) return;
  if (!carry.moved) {
    if (Math.hypot(event.clientX - carry.x, event.clientY - carry.y) < 5) return;
    carry.moved = true;
    const { pane, session } = carry.what;
    $("ghost").textContent = pane ? paneName(pane) : session!.title;
    $("ghost").hidden = false;
    $("cover").hidden = false;
    // A carry selects nothing, not even the text it passes over.
    getSelection()?.removeAllRanges();
  }
  // It moves by a transform, which lays nothing out again.
  $("ghost").style.transform = `translate(${event.clientX + 12}px, ${event.clientY + 12}px)`;
  carry.drop = dropAt(event.clientX, event.clientY);
  outline(carry.drop);
});

// Nor does the press that may begin one start a selection where it passes.
document.addEventListener("selectstart", (event) => carry && event.preventDefault());

document.addEventListener("pointerup", () => {
  const done = carry;
  carry = null;
  if (!done?.moved) return;
  carried = Date.now();
  $("ghost").hidden = true;
  $("cover").hidden = true;
  outline(null);
  const { drop, what } = done;
  if (!drop) return;
  if (drop.domain !== undefined) return run("assign", { domain: drop.domain, sessions: [refOf(what.session!)] });
  const spot: Spot = drop.target ? { how: drop.how, before: drop.before, target: drop.target, at: drop.at } : "tab";
  const pane = what.pane ?? panes.find((item) => item.key === keyOf(what.session!));
  if (pane) showPane(pane, spot);
  else openSession(what.session!, spot);
});
