// The views: the map, the terminals or the monitor fill the window, with the
// session list beside each and, on the map, the panel of the domain in focus.
// The list and the panel can be dragged wider, and the window zoomed.

import { showMonitor } from "../monitor/monitor";
import { $, dragging, keep } from "../shared/dom";
import type { DomainId } from "../shared/types";
import { renderList } from "./list";
import { renderPanel } from "./panel";
import { tauri } from "./requests";
import { domainById, map, type Side, state, type View, WIDTHS } from "./state";
import { arrange } from "./tiling";

const MAP_ROOM = 240; // The least width the list and the panel leave the map.
// The sizes the window can be zoomed to, as multiples of its actual size.
export const ZOOMS = [0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2];

export const freeLeft = () => (state.listed ? state.widths.list : 0);
export const freeRight = () => innerWidth - ($("panel").hidden ? 0 : state.widths.panel);
export const fit = () => map.fit(freeLeft(), freeRight());
/** What lies at a screen point, under the cover a carry spreads. */
export const under = (x: number, y: number) => document.elementsFromPoint(x, y).find((node) => node !== $("cover"));
/** ID of the domain drawn under a screen point, unless something covers the map there. */
export const domainUnder = (x: number, y: number) => (under(x, y) === $("map") ? map.domainAt(x, y) : null);

export function show(view: View) {
  state.view = view;
  const shell = view === "shell";
  $("shell").hidden = !shell;
  for (const name of ["map", "shell", "monitor"]) $(`show-${name}`).classList.toggle("on", view === name);
  $("views").dataset.view = view;
  document.body.classList.toggle("on-map", view === "map");
  document.body.classList.toggle("on-shell", shell);
  showMonitor(view === "monitor");
  renderPanel();
  if (!shell) (document.activeElement as HTMLElement | null)?.blur();
  arrange();
}

export function showList(listed: boolean) {
  state.listed = listed;
  document.body.classList.toggle("listed", listed);
  $("toggle-list").classList.toggle("on", listed);
  keep("list", listed ? "shown" : "hidden");
}

/**
 * The narrowest a part is drawn. The list is never narrower than the window's
 * buttons, the list's toggle and the view switch at its top, which would
 * otherwise hang over its edge; the window's buttons take less of the page as
 * it is zoomed.
 */
function leastOf(part: Side) {
  if (part !== "list") return WIDTHS[part][0];
  const chrome = $("chrome");
  const room = parseFloat(getComputedStyle(chrome).getPropertyValue("--chrome"));
  return Math.max(WIDTHS.list[0], Math.ceil(chrome.getBoundingClientRect().left + room) + 8);
}

/** Sets the width of the session list or the domain panel, or puts it back to the usual one. */
export function setWidth(part: Side, width?: number) {
  const [least, usual, most] = WIDTHS[part];
  state.widths[part] = Math.round(Math.min(most, Math.max(least, width || usual)));
  keep(`${part}-width`, state.widths[part]);
  fitWidths();
}

/**
 * Draws the list and the panel at their widths, narrowed as far as their
 * least while a small window would leave the map too little room. The width
 * chosen is kept as it is, so a list widened for the buttons at one zoom is
 * as narrow as before at another.
 */
function fitWidths() {
  const spare = innerWidth - MAP_ROOM - state.widths.list - state.widths.panel;
  for (const part of ["panel", "list"] as const) {
    const width = Math.max(leastOf(part), state.widths[part] + Math.min(0, spare / 2));
    document.body.style.setProperty(`--${part}`, `${Math.round(width)}px`);
  }
}

addEventListener("resize", fitWidths);

// Each edge drags to resize, and a double click puts it back.
// A drag stops at what the list can be drawn at, so the edge never leaves the pointer.
dragging($("list-edge"), (event) => setWidth("list", Math.max(leastOf("list"), event.clientX)));
dragging($("panel-edge"), (event) => setWidth("panel", innerWidth - event.clientX));
$("list-edge").addEventListener("dblclick", () => setWidth("list"));
$("panel-edge").addEventListener("dblclick", () => setWidth("panel"));

export function focus(id: DomainId | null) {
  Object.assign(state, { focus: id, nested: false });
  map.mark({ focus: id });
  renderPanel();
  renderList();
  const domain = domainById(id);
  if (domain) map.bring(domain.x, domain.y, (freeLeft() + freeRight()) / 2, innerHeight / 2);
}

/** Draws the whole window larger or smaller, as Claude's desktop app does, and keeps the size. */
export function zoomTo(level: number) {
  state.zoom = level;
  keep("zoom", level);
  // The window's buttons keep their size, so the page makes them more room, or less.
  document.body.style.setProperty("--zoom", String(level));
  fitWidths();
  return tauri!.webview.getCurrentWebview().setZoom(level);
}
