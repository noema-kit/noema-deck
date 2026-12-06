// Keys: what each shortcut does, the command center that runs any of them by
// name, and Escape, which closes what is in front.

import { closeConnect, openConnect } from "../settings/hosts";
import { closeSettings, openSettings } from "../settings/settings";
import { $, targetOf } from "../shared/dom";
import { actionFor, ACTIONS, display, keyOf as keyOn } from "../shared/keys";
import { shortPath } from "../shared/path";
import { focusFilter, inEditor, saveDoc, showSection, sideKey, toggleSection, toggleSide } from "../side/side";
import { showChat } from "./chats";
import { closeCommands, openCommands, setupCommands } from "./commands";
import { closeNamer } from "./domains";
import { goToPane, goToTab, goToWaiting, openShell, reopenClosed, sendAway, showPane, stopPane, tabAt } from "./panes";
import { closePicker } from "./picker";
import { tauri } from "./requests";
import { closeStarter, openStarter } from "./starter";
import { state, type TermPane } from "./state";
import { groups } from "./tiling";
import { fit, focus, show, showList, ZOOMS, zoomTo } from "./views";

/** What each shortcut does. `shared/keys.ts` says which key each is on. */
const SHORTCUTS: Record<string, () => unknown> = {
  map: () => show("map"),
  shell: () => show("shell"),
  monitor: () => show("monitor"),
  fit: () => fit(),
  list: () => showList(!state.listed),
  // The list's button, which a hidden list takes out of sight.
  new_session: () => openStarter($("new-session")),
  next_open: () => goToTab(1),
  previous_open: () => goToTab(-1),
  next_tab: () => goToTab(1),
  previous_tab: () => goToTab(-1),
  ...Object.fromEntries([1, 2, 3, 4, 5, 6, 7, 8].map((n) => [`tab_${n}`, () => tabAt(n - 1)])),
  tab_last: () => tabAt(-1),
  needs_you: () => goToWaiting(),
  face: () => state.view === "shell" && state.active && showChat(state.active as TermPane, !(state.active as TermPane).reads),
  new_shell: () => openShell(),
  connect: () => openConnect(),
  clear: () => state.active?.face.clear(),
  find: () => state.view === "shell" && state.active?.face.find(),
  // A sheet in front closes first; out of the terminal there is no pane to close.
  close_pane: () => closeFront() || (state.view === "shell" && state.active && stopPane(state.active)),
  background: () => state.view === "shell" && state.active && sendAway(state.active),
  reopen_pane: () => reopenClosed(),
  split_right: () => openShell(undefined, "row"),
  split_down: () => openShell(undefined, "column"),
  next_pane: () => goToPane(1),
  previous_pane: () => goToPane(-1),
  pane_left: () => goToPane("left"),
  pane_right: () => goToPane("right"),
  pane_up: () => goToPane("up"),
  pane_down: () => goToPane("down"),
  // A browser zooms its own page, so there it keeps these keys.
  ...(tauri && {
    zoom_in: () => zoomTo(ZOOMS[Math.min(ZOOMS.indexOf(state.zoom) + 1, ZOOMS.length - 1)]),
    zoom_out: () => zoomTo(ZOOMS[Math.max(ZOOMS.indexOf(state.zoom) - 1, 0)]),
    zoom_reset: () => zoomTo(1),
  }),
  files: () => toggleSection("files"),
  changes: () => toggleSection("changes"),
  side: () => toggleSide(),
  save: () => saveDoc(),
  go_to_file: () => {
    showSection("files", true);
    focusFilter();
  },
  settings: () => ($("settings").hidden ? openSettings() : closeSettings()),
  shortcuts: () => openSettings("shortcuts"),
  commands: () => openCommands(true),
  go_to_tab: () => openCommands(false),
  search: () => {
    showList(true);
    $("list-search").focus();
    $("list-search").select();
  },
};

/**
 * What a key press asks of Deck, if anything. A terminal lets these keys
 * through, and the side panel takes ⌘F and ⌘W for itself.
 */
export function shortcut(event: KeyboardEvent) {
  const target = targetOf(event);
  const action = actionFor(event, Boolean(target?.closest?.(".pane")));
  const side = sideKey(target, action);
  return side === undefined ? (SHORTCUTS[action ?? ""] ?? null) : side;
}

document.addEventListener(
  "keydown",
  (event) => {
    const act = shortcut(event);
    if (!act) return;
    event.preventDefault();
    act();
  },
  true,
);

/** Closes the sheet or popup in front, if one is open. True when one was. */
function closeFront() {
  if (closeConnect() || closeCommands()) return true;
  if (!$("settings").hidden) closeSettings();
  else if (!$("picker").hidden) closePicker();
  else if (!$("starter").hidden) closeStarter();
  else if (!$("namer").hidden) closeNamer();
  else return false;
  return true;
}

// The command center offers every shortcut by name, but those that pick a tab by its place, and the open tabs in their groups' order.
setupCommands({
  commands: () =>
    ACTIONS.filter((action) => SHORTCUTS[action.id] && !/^(tab_|commands$|go_to_tab$)/.test(action.id)).map((action) => ({
      id: action.id,
      title: action.label,
      meta: action.group,
      key: display(keyOn(action.id)),
      run: SHORTCUTS[action.id],
    })),
  tabs: () =>
    groups(state.layout)
      .flatMap((group) => group.tabs)
      .map((pane) => ({
        title: pane.title.textContent ?? "",
        meta: [pane.host, pane.folder && shortPath(pane.folder)].filter(Boolean).join(" · "),
        front: pane === state.active,
        mark: pane.tab.querySelector(".kind > svg")?.cloneNode(true) as Element | null,
        run: () => showPane(pane),
      })),
});

document.addEventListener("keydown", (event) => {
  if (event.key !== "Escape" || closeFront()) return;
  // Inside a terminal the key belongs to the agent, and in the editor to its own find bar.
  const on = document.activeElement as HTMLElement;
  if (on.closest(".pane") || inEditor(on)) return;
  if (on !== document.body) on.blur();
  else if (state.view === "map") focus(null);
});
