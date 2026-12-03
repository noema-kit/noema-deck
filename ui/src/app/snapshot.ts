// Map requests and the snapshots they answer. The core owns every rule, so
// each change is a request, sent one after another, and the snapshot it
// answers is drawn on the map and in the lists around it.

import { showProfile } from "../settings/profile";
import { apply, look } from "../settings/theme";
import { $ } from "../shared/dom";
import { setMoved } from "../shared/keys";
import type { Snapshot } from "../shared/types";
import { renderList } from "./list";
import { renderPanel } from "./panel";
import { renderPicker } from "./picker";
import { send } from "./requests";
import { rememberSoon } from "./restore";
import { paneName } from "./sessions";
import { domainById, keyOf, map, panes, state } from "./state";
import { complain } from "./toast";

let drawn = ""; // The snapshot on screen, as the text it arrived in.

let mapping: Promise<unknown> = Promise.resolve(); // The map request last sent, which the next one waits for.

/**
 * Sends a map request once the one before it is answered. Sent at once, a
 * later change could reach the core first and be undone by an earlier one,
 * and an older snapshot could be drawn over a newer one.
 */
function call(command: string, args?: object) {
  const reply = mapping.then(() => send<Snapshot>("map", args ? { command, args } : { command }));
  mapping = reply.catch(() => {});
  return reply;
}

/** Sends a request and draws the answer. Resolves to false when it is refused. */
export async function run(command: string, args?: object) {
  let snapshot: Snapshot;
  try {
    snapshot = await call(command, args);
  } catch (error) {
    complain(error as Error);
    return false;
  }
  // A new session whose agent has chosen its ID goes by that ID from now on.
  for (const [given, chosen] of snapshot.replaced) {
    for (const pane of panes.filter((pane) => pane.key === keyOf(given))) {
      pane.key = keyOf(chosen);
      rememberSoon();
    }
  }
  // Most refreshes find nothing new, and then nothing is drawn again.
  const text = JSON.stringify(snapshot);
  if (text !== drawn) {
    [drawn, state.snapshot] = [text, snapshot];
    render();
  }
  if (JSON.stringify(snapshot.appearance) !== JSON.stringify(look.wanted)) await apply(snapshot.appearance);
  return true;
}

/** Draws a new snapshot. */
function render() {
  const { domains, links } = state.snapshot;
  setMoved(state.snapshot.shortcuts ?? {});
  showProfile(state.snapshot.profile);
  if (state.focus !== null && !domainById(state.focus)) state.focus = null;
  map.chart(domains, links);
  map.mark({ focus: state.focus });
  renderPanel();
  renderList();
  if (!$("picker").hidden) renderPicker();
  $("empty").hidden = domains.length > 0;
  for (const pane of panes) {
    if (!pane.title.querySelector("input")) pane.title.textContent = paneName(pane);
  }
}
