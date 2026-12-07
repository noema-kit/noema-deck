// Interface for Noema Deck. The core owns every rule; the page sends
// requests, hands each snapshot to the map and fills the lists around it.
// This module starts it: it lends each part of the page what it needs, puts
// back the last run's widths, list and panes, and takes files other programs
// ask the window to show. The parts are in `app/`, and the features they
// draw on in folders of their own.

import { showChat } from "./app/chats";
import { agentMark, AGENTS, icon, type ICONS } from "./app/icons";
import { arrangeParts, partsFrom } from "./app/list";
import { tick } from "./app/moods";
import { contextOf, openSession, openShell, showPane } from "./app/panes";
import { paneCall, send, showOutside, tauri } from "./app/requests";
import { findStrays, reopen } from "./app/restore";
import { paneName, readable } from "./app/sessions";
import { run } from "./app/snapshot";
import { openStarter } from "./app/starter";
import { choices, map, type Opening, panes, sessionByKey, state, type TermPane } from "./app/state";
import { arrange } from "./app/tiling";
import { toast } from "./app/toast";
import { fit, setWidth, show, showList, ZOOMS, zoomTo } from "./app/views";
import { restyleMonitor, setupMonitor, watchHost } from "./monitor/monitor";
import { setupAgents } from "./settings/agents";
import { listedHosts, setupHosts } from "./settings/hosts";
import { setupProfile } from "./settings/profile";
import { closeSettings, openSettings, setupSettings } from "./settings/settings";
import { look, watch } from "./settings/theme";
import { setupUsage } from "./settings/usage";
import { $, composing, keep, kept, targetOf } from "./shared/dom";
import { label as labelKeys } from "./shared/keys";
import "./shared/tip";
import type { FilesReply, HostsReply, Target } from "./shared/types";
import { openTarget, restoreSide, setupSide } from "./side/side";

// What the self-test and the screenshot script reach through
// `window.deckTest`. The self-test imports it from here, so it waits for the
// page to start.
export type { Face, Pane, TermPane } from "./app/state";
export { map, panes, state, timing } from "./app/state";
export { send } from "./app/requests";
export { setWidth, show, showList } from "./app/views";
export { reopen } from "./app/restore";
export { screenText } from "./app/terminal";
export { dropFiles } from "./app/links";

for (const view of ["map", "shell", "monitor"] as const) $(`show-${view}`).addEventListener("click", () => show(view));
window.addEventListener("focus", () => {
  run("refresh");
  tick();
});

// A browser tab can go away without closing its panes, so stop their processes.
window.addEventListener("pagehide", () => {
  if (tauri) return;
  for (const pane of panes) {
    if (pane.id === null) continue;
    const request = JSON.stringify({ command: "close", args: { pane: pane.id } });
    navigator.sendBeacon("/pane", new Blob([request], { type: "application/json" }));
  }
});

// The self-test and the screenshot script, which run from outside the page,
// reach it through this. Nothing of theirs loads until one of them asks.
window.deckTest = () => import("./test/selftest");

// The Enter that picks an input method's candidate only picks it: no field
// takes it as its own, to send or rename. A terminal's own text area keeps
// it, as xterm.js composes for itself.
document.addEventListener("keydown", (event) => event.key === "Enter" && composing(event) && !targetOf(event).closest(".xterm") && event.stopImmediatePropagation(), true);
// The desktop window on macOS draws under its title bar, where the window's buttons sit.
document.body.classList.toggle("overlaid", Boolean(tauri) && navigator.userAgent.includes("Mac"));
// In full screen the window's buttons are gone, and their room with them.
tauri?.event.listen<boolean>("fullscreen", ({ payload }) => document.body.classList.toggle("full-screen", payload));
// A new look repaints the map and restyles every pane.
let shownMode: typeof look.mode = null; // Light or dark, as the panes were last told.
watch(({ painter, mode }) => {
  map.paintWith(painter);
  for (const pane of panes) pane.face.restyle(Boolean(shownMode) && mode !== shownMode);
  shownMode = mode;
  restyleMonitor();
  // A pane whose agent kept the old colours gains its button to reopen it in its own, and one that is in step again loses it.
  arrange();
});
setupSettings({
  appearance: (appearance) => run("set_appearance", { appearance }),
  shortcuts: (shortcuts) => run("set_shortcuts", { shortcuts }),
  fonts: () => send("fonts", {}),
  choices: {
    "face-choice": (chosen) => (chosen && keep("face", (choices.opensAs = chosen as Opening)), choices.opensAs),
    "wake-choice": (chosen) => (chosen && keep("wake", (choices.wakesOn = chosen)), choices.wakesOn),
    "first-agent-choice": (chosen) => (chosen && keep("first-agent", (choices.firstAgent = chosen)), choices.firstAgent),
    "notify-choice": (chosen) => {
      if (chosen) keep("notify", (choices.notifies = chosen));
      // A browser asks leave once it is wanted.
      if (chosen === "on" && !tauri && window.Notification?.permission === "default") Notification.requestPermission();
      return choices.notifies;
    },
    "editor-keys-choice": (chosen) => {
      if (chosen) {
        keep("editor-keys", (choices.editorKeys = chosen));
        import("./side/editor").then((editor) => editor.useVim(chosen === "vim"));
      }
      return choices.editorKeys;
    },
    "chat-size-choice": (chosen) => {
      if (chosen) keep("chat-size", (choices.chatSize = chosen));
      document.documentElement.style.setProperty("--chat-size", `${choices.chatSize}px`);
      return choices.chatSize;
    },
    "chat-width-choice": (chosen) => {
      if (chosen) keep("chat-width", (choices.chatWidth = chosen));
      document.documentElement.style.setProperty("--chat-width", `${choices.chatWidth}px`);
      return choices.chatWidth;
    },
  },
});
setupProfile((profile) => run("set_profile", { profile }));
setupUsage({
  usage: () => send("usage", {}),
  limits: (request) => send("limits", request),
  agents: AGENTS,
  agentMark,
  session: sessionByKey,
  open: (session) => {
    closeSettings();
    openSession(session);
  },
});
setupMonitor({
  sample: (host) => send("monitor", { host }),
  hosts: () => listedHosts().map((host) => host.name),
  // An open pane by the ID the core gave it, as the lists show it.
  pane: (id) => {
    const pane = panes.find((item) => item.id === id);
    return pane ? { id, name: paneName(pane), mark: () => agentMark(pane.agent, pane.host), show: () => showPane(pane) } : null;
  },
});
setupAgents({
  keep: (agents) => run("set_agents", { agents }),
  icon,
  mark: () => agentMark("acp"),
});
setupHosts({
  ask: (command, args) => send<HostsReply>("hosts", { command, args }),
  keep: (command, args) => run(command, args),
  connect: (host) => {
    closeSettings();
    return openShell(undefined, "tab", undefined, host);
  },
  monitor: (host) => {
    closeSettings();
    show("monitor");
    watchHost(host);
  },
  session: (host) => {
    closeSettings();
    openStarter($("new-session"), null, { host });
  },
  settings: () => openSettings("hosts"),
  inSettings: () => !$("settings").hidden,
  tell: toast,
  icon,
});
setupSide({
  files: (command, args) => send<FilesReply>("files", { command, args }),
  toast,
  icon: (name) => icon(name as keyof typeof ICONS),
  showTerminal: () => state.view !== "shell" && show("shell"),
  focusPane: () => state.active?.face.focus(),
  outside: showOutside,
  context: () => contextOf(state.active),
  activePane: () => state.active?.serial ?? null,
  served: async () => (state.active?.id == null ? [] : ((await paneCall("served", { pane: state.active.id })).ports ?? [])),
  // Notes on the changes go to the active session's chat, unless its terminal runs it.
  say(text) {
    const pane = state.active as TermPane | null;
    if (!pane?.key || !readable(pane.agent, pane.host) || pane.runs === "terminal") return false;
    showChat(pane, true).then(() => pane.chat?.say(text));
    return true;
  },
});
const zoom = Number(kept("zoom"));
if (tauri && zoom !== 1 && ZOOMS.includes(zoom)) zoomTo(zoom);
setWidth("list", Number(kept("list-width")));
setWidth("panel", Number(kept("panel-width")));
showList(kept("list") !== "hidden");
try {
  state.unfolded = new Set(JSON.parse(kept("tree") ?? "[]"));
  state.folded = new Set(JSON.parse(kept("sections") ?? "[]"));
  state.parts = partsFrom(kept("parts"));
  arrangeParts();
} catch {
  // A list kept by an older run starts as it is.
}
labelKeys();
show("map");
restoreSide();
if ((await run("snapshot")) && map.fresh) fit();
// Once the panes kept are found again, so are shells no pane was kept for.
reopen().then(findStrays);
// The chat and its Markdown load once the window has settled, so the first chat opens as fast as the next.
setTimeout(() => import("./chat/chat").then(() => import("./markdown/markdown")).catch(() => {}), 2000);

// Files other programs ask the window to show: the Finder's Open With, and
// `noema-deck open` or a `noema-deck://` link elsewhere.
async function takeOpened() {
  const targets = await tauri!.core.invoke<Target[]>("opened");
  for (const target of targets) await openTarget(target.path, target.line, target.column, true);
}
if (tauri) {
  tauri.event.listen("opened", takeOpened);
  takeOpened();
}
