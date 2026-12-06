// Starting a session: a card that chooses an agent, a domain and a folder,
// and whether the session opens as a chat or in a terminal. It opens under
// what asked for it, or, from ⌘N and the command center, where the command
// center stands. A strip's + has a menu instead, which starts a tab of its
// group at a click.

import { listedHosts } from "../settings/hosts";
import { $, button, el, targetOf } from "../shared/dom";
import { display, keyOf } from "../shared/keys";
import { closeMenu, menu, menuHeading, menuItem, menuRule } from "../shared/menu";
import { shortPath, slash } from "../shared/path";
import type { Agent, DomainId } from "../shared/types";
import { AGENTS, agentChoice, agentMark, agentName, type Chosen, icon } from "./icons";
import { openShell, startSession } from "./panes";
import { openPicker } from "./picker";
import { readable } from "./sessions";
import { choices, type Opening, sessionByKey, state } from "./state";
import { toast } from "./toast";

/** Where a session is asked to start, as a strip's tab in front works. */
type Place = { folder?: string; host?: string };

const NO_DOMAIN = "Add a domain first: double-click the map.";

const starting = { anchor: null as HTMLElement | null, chosen: { agent: "claude" } as Chosen, folder: "~", face: "terminal" as Opening }; // What the starter opened from, the agent and face chosen in it, and the folder it offers on this machine.

/**
 * Fits the starter to the machine chosen in it. On a host only Claude Code
 * can be started, as Deck can follow only a session whose ID it chose, and
 * the folder is one there: the one kept for the host, or its home.
 */
function fitStarter() {
  const host = listedHosts().find((item) => item.name === $("starter-host").value);
  if (host) starting.chosen = { agent: "claude" };
  const named = state.snapshot.agents.map((agent) => agent.name);
  agentChoice($("starter-agent"), starting.chosen, (chosen) => ((starting.chosen = chosen), faceChoice()), undefined, host ? "claude" : undefined, named);
  faceChoice();
  $("starter-folder").value = host ? (host.folder ?? "~") : starting.folder;
  $("starter-folder").placeholder = host ? `Folder on ${host.name}, such as ~/project` : "Folder, such as ~/project";
  // The folders offered are this machine's.
  host ? $("starter-folder").removeAttribute("list") : $("starter-folder").setAttribute("list", "folders");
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
 * Opens the starter for a new session in `domain`, or where the active
 * session is, at `at` when given: under `anchor`, or centred. A second ask
 * from the same anchor closes it.
 */
function open(anchor: HTMLElement | null, under: boolean, domain?: DomainId | null, at?: Place) {
  if (!$("starter").hidden && starting.anchor === anchor) return closeStarter();
  closeStarter();
  const { domains, sessions, last_folder: last, last_agent } = state.snapshot;
  if (!domains.length) return toast(NO_DOMAIN);
  starting.anchor = anchor;
  const byName = [...domains].sort((a, b) => a.name.localeCompare(b.name));
  $("starter-domain").replaceChildren(...byName.map(({ id, name }) => el("option", { value: String(id), textContent: name })));
  const current = sessionByKey(state.active?.key)?.domains[0];
  $("starter-domain").value = String(domain ?? state.focus ?? current ?? byName[0].id);
  const folders = [...new Set(sessions.map((session) => session.folder).filter(Boolean))] as string[];
  $("folders").replaceChildren(...folders.map((value) => el("option", { value })));
  starting.folder = at?.folder ?? last ?? folders[0] ?? "~";
  $("starter-name").value = "";
  // An agent named in Settings is chosen by its name each time.
  const used = last_agent === "acp" ? "claude" : (last_agent ?? "claude");
  starting.chosen = { agent: choices.firstAgent === "last" ? used : (choices.firstAgent as Agent) };
  starting.face = choices.opensAs;
  // Where it runs: this machine, or a host, as the active pane is on one.
  const hosts = listedHosts();
  $("starter-host").replaceChildren(el("option", { value: "", textContent: "This Mac" }), ...hosts.map(({ name }) => el("option", { value: name, textContent: `On ${name}` })));
  const on = at ? at.host : state.view === "shell" ? state.active?.host : undefined;
  $("starter-host").value = hosts.some((host) => host.name === on) ? on! : "";
  $("starter-host").hidden = !hosts.length;
  fitStarter();
  if (at?.host && at.folder) $("starter-folder").value = at.folder;

  const card = $("starter");
  card.classList.toggle("centred", !under);
  card.hidden = false;
  if (under && anchor) {
    const box = anchor.getBoundingClientRect();
    card.style.left = `${Math.max(8, Math.min(box.left, innerWidth - card.offsetWidth - 8))}px`;
    card.style.top = `${Math.max(8, Math.min(box.bottom + 6, innerHeight - card.offsetHeight - 8))}px`;
    anchor.setAttribute("aria-expanded", "true");
  } else card.style.left = card.style.top = "";
  $("starter-name").focus();
}

/** Opens the starter where the command center stands, over the dimmed window, the same with the list shown or hidden. */
export function openStarter(anchor: HTMLElement | null, domain?: DomainId | null, at?: Place) {
  open(anchor, false, domain, at);
}

/** Opens the starter under the row of the list that asks for it, aimed at `domain` or the one the list is on. */
export function openHere(anchor: HTMLElement, domain?: DomainId | null) {
  open(anchor, true, domain);
}

/** Puts the starter away; focus inside it goes back to what opened it. */
export function closeStarter() {
  if ($("starter").hidden) return;
  const { anchor } = starting;
  const within = $("starter").contains(document.activeElement);
  $("starter").hidden = true;
  if (anchor?.getAttribute("aria-expanded") === "true") anchor.setAttribute("aria-expanded", "false");
  if (within) anchor?.focus();
  starting.anchor = null;
}

// A session the agents already keep joins the chosen domain from the history.
$("starter-existing").addEventListener("click", () => {
  const domain = Number($("starter-domain").value);
  closeStarter();
  openPicker(domain);
});

$("starter").addEventListener("submit", (event) => {
  event.preventDefault();
  const folder = $("starter-folder").value.trim();
  if (!folder) return toast("Enter a folder for the session.");
  const [domain, name, host] = [Number($("starter-domain").value), $("starter-name").value.trim() || null, $("starter-host").value || undefined];
  closeStarter();
  const { agent, acp } = starting.chosen;
  startSession(domain, folder, name, agent!, { host, acp, chat: starting.face === "chat" });
});

// It closes on a click outside it, though not on what opened it, whose own click closes it.
document.addEventListener("pointerdown", (event) => {
  const on = targetOf(event);
  if (!on.closest("#starter") && !starting.anchor?.contains(on)) closeStarter();
});

let adding: { anchor: HTMLElement; box: HTMLElement } | null = null; // The menu a strip's + opened, which a second click closes.

/**
 * The menu of a strip's +: one more tab for its group, where its tab in front
 * works. A shell, or a new session of an agent in the domain of that tab's
 * session, starts at a click; New session… opens the starter there for the rest.
 */
export function newTabMenu(anchor: HTMLElement) {
  if (adding?.box.isConnected && adding.anchor === anchor) return closeMenu();
  const { domains, sessions, agents, last_folder: last } = state.snapshot;
  const front = state.active;
  const host = front?.host ?? undefined;
  const folder = front?.folder ?? last ?? "~";
  const domain = sessionByKey(front?.key)?.domains[0] ?? sessions.find((session) => session.folder === folder)?.domains[0] ?? state.focus ?? domains[0]?.id;
  // On a host Deck starts only Claude Code; an agent named in Settings runs by its name.
  const known = (Object.keys(AGENTS) as Agent[]).filter((agent) => agent !== "acp" && (!host || agent === "claude"));
  const chosen: Chosen[] = [...known.map((agent) => ({ agent })), ...(host ? [] : agents.map(({ name }) => ({ agent: "acp" as const, acp: name })))];
  const start = ({ agent, acp }: Chosen) => (domain === undefined ? toast(NO_DOMAIN) : startSession(domain, folder, null, agent!, { host, acp }));
  const box = menu(anchor, [
    menuHeading(shortPath(slash(folder)) + (host ? ` on ${host}` : "")),
    menuItem("Shell", () => openShell(), { mark: agentMark(undefined, host), hint: display(keyOf("new_shell")) }),
    ...chosen.map((choice) => menuItem(agentName(choice), () => start(choice), { mark: agentMark(choice.agent!) })),
    menuRule(),
    // After the menu has closed and given the keys back, so they go to the starter.
    menuItem("New session…", () => setTimeout(() => openStarter(anchor, domain, { folder, host })), { mark: icon("add"), hint: display(keyOf("new_session")) }),
  ]);
  box.classList.add("new-tab");
  adding = { anchor, box };
}
