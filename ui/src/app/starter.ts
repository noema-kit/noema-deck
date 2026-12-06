// Starting a session: choose an agent, a domain and a folder, and whether it
// opens as a chat or in a terminal.

import { listedHosts } from "../settings/hosts";
import { $, button, el, targetOf } from "../shared/dom";
import type { Agent, DomainId } from "../shared/types";
import { agentChoice, type Chosen, icon } from "./icons";
import { openShell, startSession } from "./panes";
import { openPicker } from "./picker";
import { readable } from "./sessions";
import { choices, type Opening, sessionByKey, state } from "./state";
import { toast } from "./toast";

const starting = { anchor: null as HTMLElement | null, chosen: { agent: "claude" } as Chosen, folder: "~", face: "terminal" as Opening }; // What the starter opened from, the agent and face chosen in it, and the folder it offers on this machine.

/**
 * Fits the starter to the machine chosen in it. On a host only Claude Code
 * can be started, as Deck can follow only a session whose ID it chose, and
 * the folder is one there: the one kept for the host, or its home.
 */
export function fitStarter() {
  const host = listedHosts().find((item) => item.name === $("starter-host").value);
  if (host) starting.chosen = { agent: "claude" };
  const named = state.snapshot.agents.map((agent) => agent.name);
  agentChoice($("starter-agent"), starting.chosen, (chosen) => ((starting.chosen = chosen), faceChoice()), undefined, host ? "claude" : undefined, named);
  faceChoice();
  $("starter-folder").value = host ? (host.folder ?? "~") : starting.folder;
  $("starter-folder").placeholder = host ? `~/project on ${host.name}` : "~/project";
  // The folders offered are this machine's.
  host ? $("starter-folder").removeAttribute("list") : $("starter-folder").setAttribute("list", "folders");
  showChosen();
}
$("starter-host").addEventListener("change", fitStarter);

/** Draws the choice of how the new session opens: as a chat, where its agent and machine allow one, or in a terminal, which an agent named in Settings has none of. */
function faceChoice() {
  const { agent } = starting.chosen;
  const can = { chat: readable(agent ?? undefined, $("starter-host").value || null), terminal: agent !== "acp" };
  if (!can[starting.face]) starting.face = can.chat ? "chat" : "terminal";
  const faces = (["chat", "terminal"] as const).map((face) => {
    const option = button(face === starting.face ? "on" : "", icon(face === "chat" ? "chat" : "shell"), face === "chat" ? "Start as a chat" : "Start in a terminal", () => ((starting.face = face), faceChoice()));
    option.setAttribute("aria-pressed", String(face === starting.face));
    option.disabled = !can[face];
    return option;
  });
  $("starter-face").replaceChildren(...faces);
}

/**
 * Opens the starter under `anchor`, or where the command center stands when
 * there is none or it is out of sight, as the list's button is while the
 * list is hidden. Only a strip's + offers a shell in it too.
 */
export function openStarter(anchor: HTMLElement | null, domain?: DomainId | null, shell = false) {
  if (!$("starter").hidden && starting.anchor === anchor) return closeStarter();
  const { domains, sessions, last_folder: last } = state.snapshot;
  if (!domains.length) return toast("Add a domain first: double-click the map.");
  starting.anchor = anchor;
  const byName = [...domains].sort((a, b) => a.name.localeCompare(b.name));
  $("starter-domain").replaceChildren(...byName.map(({ id, name }) => el("option", { value: String(id), textContent: name })));
  const current = sessionByKey(state.active?.key)?.domains[0];
  $("starter-domain").value = String(domain ?? state.focus ?? current ?? byName[0].id);
  const folders = [...new Set(sessions.map((session) => session.folder).filter(Boolean))] as string[];
  $("folders").replaceChildren(...folders.map((value) => el("option", { value })));
  starting.folder = last ?? folders[0] ?? "~";
  $("starter-name").value = "";
  $("starter-shell").hidden = !shell;
  // An agent named in Settings is chosen by its name each time.
  const used = state.snapshot.last_agent === "acp" ? "claude" : (state.snapshot.last_agent ?? "claude");
  starting.chosen = { agent: choices.firstAgent === "last" ? used : (choices.firstAgent as Agent) };
  starting.face = choices.opensAs;
  // Where it runs: this machine, or a host, as the active pane is on one.
  const hosts = listedHosts();
  $("starter-host").replaceChildren(el("option", { value: "", textContent: "This Mac" }), ...hosts.map(({ name }) => el("option", { value: name, textContent: `On ${name}` })));
  $("starter-host").value = hosts.some((host) => host.name === state.active?.host) && state.view === "shell" ? state.active!.host! : "";
  $("starter-on").hidden = !hosts.length;
  fitStarter();

  // Under its anchor it is a popup; with none in sight it stands as the command center does, over the dimmed window.
  const box = anchor?.getBoundingClientRect();
  $("starter").classList.toggle("centred", !box?.width);
  $("starter").hidden = false;
  const { offsetWidth: wide, offsetHeight: tall } = $("starter");
  const [left, top] = box?.width ? [box.left, box.bottom + 6] : [(innerWidth - wide) / 2, innerHeight * 0.13];
  $("starter").style.left = `${Math.max(8, Math.min(left, innerWidth - wide - 8))}px`;
  $("starter").style.top = `${Math.max(8, Math.min(top, innerHeight - tall - 8))}px`;
  $("starter-name").focus();
}

// The chips say what each holds: the domain, as found on the map, the machine and the folder.
// A list's chip is as wide as its choice, which it shows, with the list laid unseen over it.
for (const [chip, name] of [["starter-domain", "locate"], ["starter-host", "host"], ["starter-folder", "folder"]] as const) {
  $(chip).previousElementSibling!.replaceChildren(icon(name));
  if (chip !== "starter-folder") {
    $(chip).before(el("span", { className: "chosen" }));
    $(chip).after(el("span", { className: "down" }, icon("fold")));
  }
}
function showChosen() {
  for (const list of [$("starter-domain"), $("starter-host")] as HTMLSelectElement[]) list.previousElementSibling!.textContent = list.selectedOptions[0]?.textContent ?? "";
}
$("starter-domain").addEventListener("change", showChosen);

export function closeStarter() {
  $("starter").hidden = true;
}

// A session the agents already keep joins the chosen domain from the history.
$("starter-existing").addEventListener("click", () => {
  closeStarter();
  openPicker(Number($("starter-domain").value));
});

// A shell, as ⌘T opens one: where the active pane works.
$("starter-shell").addEventListener("click", () => {
  closeStarter();
  openShell();
});

$("starter").addEventListener("submit", (event) => {
  event.preventDefault();
  const folder = $("starter-folder").value.trim();
  if (!folder) return toast("Enter a folder for the session.");
  closeStarter();
  const { agent, acp } = starting.chosen;
  startSession(Number($("starter-domain").value), folder, $("starter-name").value.trim() || null, agent!, { host: $("starter-host").value || undefined, acp, chat: starting.face === "chat" });
});

document.addEventListener("pointerdown", (event) => {
  if (!targetOf(event).closest("#starter") && !starting.anchor?.contains(targetOf(event))) closeStarter();
});
