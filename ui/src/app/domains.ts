// The domains on the map: naming a new one, panning and zooming, moving a
// domain, focusing it or linking it to another, and arranging them all.

import { $ } from "../shared/dom";
import type { Domain, DomainId } from "../shared/types";
import { run } from "./snapshot";
import { domainById, map, state } from "./state";
import { toast } from "./toast";
import { domainUnder, fit, focus } from "./views";

// Naming a new domain

/** Adds one domain, or a folder's tree of domains when the text is a folder's path. */
export async function addDomain(text: string, where: object) {
  if (!text.startsWith("/") && !text.startsWith("~")) return run("add_domain", { name: text, ...where });
  if (await run("import", { folder: text, ...where })) fit();
}

let whenNamed: ((name: string) => unknown) | null = null; // What the name box does with the name it is given.

export function openNamer(x: number, y: number, onName: (name: string) => unknown) {
  whenNamed = onName;
  $("namer").style.left = `${Math.min(x, innerWidth - 312)}px`;
  $("namer").style.top = `${Math.min(y, innerHeight - 48)}px`;
  $("namer").hidden = false;
  $("namer-input").value = "";
  $("namer-input").focus();
}

export function closeNamer() {
  $("namer").hidden = true;
  whenNamed = null;
}

$("namer").addEventListener("submit", (event) => {
  event.preventDefault();
  const [name, onName] = [$("namer-input").value.trim(), whenNamed];
  if (!name) return toast("Enter a name for the domain.");
  closeNamer();
  onName!(name);
});
$("namer-input").addEventListener("blur", closeNamer);

// The map: pan, zoom, move, focus and link

/** A press on the map: a pan, or with a domain under it, moving the domain or drawing a link from it. */
type Drag = ({ kind: "pan" } | { kind: "move" | "link"; domain: Domain; origin: { x: number; y: number } }) & { from: number[]; x: number; y: number; moved: boolean };
let drag: Drag | null = null;

$("map").addEventListener("pointerdown", (event) => {
  if (event.button !== 0) return;
  map.hold();
  const [x, y] = [event.clientX, event.clientY];
  const domain = domainById(map.domainAt(x, y));
  const press = { from: [x, y], x, y, moved: false };
  drag = domain ? { ...press, kind: event.shiftKey ? "link" : "move", domain, origin: { x: domain.x, y: domain.y } } : { ...press, kind: "pan" };
  $("map").setPointerCapture(event.pointerId);
});

$("map").addEventListener("pointermove", (event) => {
  const [x, y] = [event.clientX, event.clientY];
  if (!drag) {
    const hover = map.domainAt(x, y);
    $("map").classList.toggle("over", hover !== null);
    return map.mark({ hover });
  }
  const [dx, dy] = [x - drag.from[0], y - drag.from[1]];
  if (!drag.moved && Math.hypot(dx, dy) < 4) return;
  drag.moved = true;
  $("map").classList.add("dragging");
  if (drag.kind === "pan") {
    map.panBy(x - drag.x, y - drag.y);
  } else if (drag.kind === "move") {
    drag.domain.x = drag.origin.x + dx / map.view.k;
    drag.domain.y = drag.origin.y + dy / map.view.k;
    map.redraw();
  } else {
    map.mark({ rubber: { from: drag.domain.id, x, y }, drop: domainUnder(x, y) });
  }
  [drag.x, drag.y] = [x, y];
});

$("map").addEventListener("pointerup", async (event) => {
  const done = drag;
  drag = null;
  if (!done) return;
  $("map").classList.remove("dragging");
  map.mark({ rubber: null, drop: null });
  if (!done.moved) return focus(done.kind === "pan" ? null : done.domain.id);
  if (done.kind === "pan") {
    map.release();
  } else if (done.kind === "move") {
    const { id: domain, x, y } = done.domain;
    if (await run("move_domain", { domain, x, y })) return;
    Object.assign(done.domain, done.origin);
    map.redraw();
  } else {
    const child = domainUnder(event.clientX, event.clientY);
    if (child !== null && child !== done.domain.id) run("link", { parent: done.domain.id, child });
  }
});

$("map").addEventListener("pointerleave", () => map.mark({ hover: null }));

$("map").addEventListener("dblclick", (event) => {
  if (map.domainAt(event.clientX, event.clientY) !== null) return;
  const position = map.toWorld(event.clientX, event.clientY);
  openNamer(event.clientX, event.clientY, (text) => addDomain(text, { position }));
});

$("map").addEventListener(
  "wheel",
  (event) => {
    event.preventDefault();
    // A pinch arrives as a wheel with the control key down, in much finer steps.
    const rate = event.ctrlKey ? 0.012 : 0.0018;
    map.zoomAt(event.clientX, event.clientY, Math.exp(-event.deltaY * rate));
  },
  { passive: false },
);

// Arranging the whole map, for a view of every domain at once

/** Places every domain on rings, and offers to put them back. */
async function arrangeMap() {
  const before = state.snapshot.domains.map(({ id, x, y }) => [id, x, y]);
  if (!before.length || !(await run("arrange"))) return;
  glide(before);
  toast("Arranged every domain.", {
    label: "Undo",
    act: async () => {
      const after = state.snapshot.domains.map(({ id, x, y }) => [id, x, y]);
      if (await run("move_domains", { moves: before })) glide(after);
    },
  });
}

/** Shows every domain in its new place, and lets each drift there from where it was. */
function glide(from: number[][]) {
  fit();
  if (map.still) return;
  const domains = state.snapshot.domains;
  const start = new Map(from.map(([id, x, y]): [DomainId, number[]] => [id, [x, y]]));
  const end = new Map(domains.map(({ id, x, y }): [DomainId, number[]] => [id, [x, y]]));
  const began = performance.now();
  const step = (now: number) => {
    // A newer snapshot has taken over the drawing.
    if (state.snapshot.domains !== domains) return;
    const t = Math.min(1, (now - began) / 550);
    const eased = 1 - (1 - t) ** 3;
    for (const domain of domains) {
      const [[x0, y0], [x1, y1]] = [start.get(domain.id) ?? end.get(domain.id)!, end.get(domain.id)!];
      [domain.x, domain.y] = [x0 + (x1 - x0) * eased, y0 + (y1 - y0) * eased];
    }
    map.redraw();
    if (t < 1) requestAnimationFrame(step);
  };
  requestAnimationFrame(step);
}

$("arrange-map").addEventListener("click", arrangeMap);
$("fit-map").addEventListener("click", () => fit());
