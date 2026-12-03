// Hosts: the machines reached over SSH. The list names them, a palette
// connects to one in a few keys, and a page of Settings keeps them. The core
// reaches every host with the person's own `ssh`; this file only draws.

import { $, button, el, hold, targetOf } from "../shared/dom";
import { copy } from "../side/panel";
import { menu, menuItem, menuRule } from "../shared/menu";
import type { Host, HostsReply, Probe } from "../shared/types";

/** What the page lends this file: requests, and what a host's row can do. */
interface Lent {
  ask: (command: string, args?: object) => Promise<HostsReply>;
  /** Changes what the core keeps of the hosts. True when it did; a refusal is shown by the page. */
  keep: (command: "save_host" | "remove_host", args: object) => Promise<boolean>;
  /** Opens a shell on a host, by its name or an address. */
  connect: (host: string) => unknown;
  /** Shows what a host is doing. */
  monitor: (host: string) => unknown;
  /** Offers a new session on a host. */
  session: (host: string) => unknown;
  settings: () => unknown;
  /** Whether Settings is in view, where a host's row says what it answered. */
  inSettings: () => boolean;
  /** Says something in passing, with one thing to do about it. */
  tell: (message: string, action?: { label: string; act: () => unknown }) => unknown;
  icon: (name: "monitor" | "add" | "host" | "edit" | "trash" | "more") => SVGElement;
}

let lent: Lent;
let hosts: Host[] = []; // Every host, also those taken out of the lists.
const connected = new Set<string>(); // The hosts with a connection open, by name.
const probes = new Map<string, Probe | "asking">(); // What each host last answered.
/** The host in the form of the Settings page, and the one it changes: none for a new host. */
let editing: { host: Host; was: Host | null } | null = null;
let forgetting = false; // Whether saving the form forgets the host's password.
let revealed = false; // Whether the Settings page lists the hidden hosts too.
let chosen = 0; // The row of the palette that Return takes.

/** The hosts a person chooses among: all but those they took out of the lists. */
export const listedHosts = () => hosts.filter((host) => !host.hidden);

const STATUS = 15000; // Milliseconds between looks at which hosts are connected.

/** A host's sign: a machine, with a mark in its corner while a connection to it is open. */
function mark(host: string) {
  const dot = el("span", { className: `dot ${connected.has(host) ? "active" : "idle"}` });
  return el("span", { className: "kind" }, lent.icon("host"), dot);
}

/** Whether a host fits what is typed, by its name or where it is. */
const fits = (host: Host, query: string) => `${host.name}\n${host.detail}`.toLowerCase().includes(query.trim().toLowerCase());

/** Draws the hosts in the list, those that fit `query`, and answers how many there are. */
export function drawHosts(now: Host[], query: string) {
  const changed = now !== hosts;
  hosts = now;
  const rows = listedHosts().filter((host) => fits(host, query)).map((host) => {
    const title = el("span", { className: "title", textContent: host.name });
    const meta = el("span", { className: "meta", textContent: host.detail === host.name ? "" : host.detail });
    const tools = el(
      "span",
      { className: "tools" },
      button("", lent.icon("monitor"), "Monitor", () => lent.monitor(host.name)),
      button("", lent.icon("more"), "More", (event) => offer(host, event.currentTarget as HTMLElement)),
    );
    const row = el("li", { className: "node leaf host", tabIndex: 0 }, mark(host.name), title, meta, tools);
    row.dataset.host = host.name;
    row.title = [host.name, host.detail, connected.has(host.name) ? "Connected" : ""].filter(Boolean).join("\n");
    row.addEventListener("click", (event) => !targetOf(event).closest("button") && lent.connect(host.name));
    row.addEventListener("keydown", (event) => event.target === row && event.key === "Enter" && lent.connect(host.name));
    row.addEventListener("contextmenu", (event) => {
      event.preventDefault();
      offer(host, row, { x: event.clientX, y: event.clientY });
    });
    return row;
  });
  hold($("host-list"), ...rows);
  if (changed) drawPage();
  if (changed && !$("connect").hidden) drawPalette();
  return rows.length;
}

/** Everything a host can be asked for, as a menu under `anchor` or at a point. */
function offer(host: Host, anchor: HTMLElement, point?: { x: number; y: number }) {
  const last = menuItem(host.config ? "Hide" : "Delete", () => remove(host));
  last.classList.add("danger");
  menu(
    anchor,
    [
      menuItem("New shell", () => lent.connect(host.name)),
      menuItem("New session", () => lent.session(host.name)),
      menuItem("Monitor", () => lent.monitor(host.name)),
      menuItem("Test", () => test(host)),
      menuRule(),
      menuItem("Edit", () => edit(host)),
      menuItem("Duplicate", () => edit({ ...host, name: `${host.name} copy`, address: host.config ? host.name : host.address, config: false, password: false }, null)),
      menuItem("Copy ssh command", () => copy(command(host))),
      connected.has(host.name) ? menuItem("Disconnect", () => disconnect(host), { hint: "Ends its panes" }) : null,
      menuRule(),
      last,
    ],
    point,
  );
}

/** What a person would type to reach a host. */
const command = (host: Host) => `ssh ${host.port ? `-p ${host.port} ` : ""}${host.address}`;

async function disconnect(host: Host) {
  await lent.ask("disconnect", { host: host.name }).catch(() => null);
  checkHosts();
}

/** What Deck keeps of a host, as the core takes it. */
const record = ({ name, address, port, folder, hidden }: Host, more: Partial<Host> = {}) => ({ name, address, port, folder, hidden, ...more });

/** Takes a host out of Deck: one added here is deleted, with its password, and one the `ssh` config names is hidden. Either can be taken back. */
async function remove(host: Host) {
  if (editing?.was?.name === host.name) stopEditing();
  if (host.config) {
    const hide = (hidden: boolean) => lent.keep("save_host", { host: record(host, { hidden }) });
    if (await hide(true)) lent.tell(`${host.name} is hidden`, { label: "Undo", act: () => hide(false) });
  } else if (await lent.keep("remove_host", { name: host.name })) {
    probes.delete(host.name);
    lent.tell(host.password ? `Deleted ${host.name} and its password` : `Deleted ${host.name}`, { label: "Undo", act: () => lent.keep("save_host", { host: record(host) }) });
  }
}

/** Asks which hosts are connected, and marks them. */
export async function checkHosts() {
  if (!listedHosts().length) return;
  const reply = await lent.ask("status").catch(() => null);
  if (!reply?.connected) return;
  const before = [...connected].sort().join();
  connected.clear();
  for (const name of reply.connected) connected.add(name);
  if ([...connected].sort().join() === before) return;
  drawHosts(hosts, $("list-search").value);
  drawPage();
  if (!$("connect").hidden) drawPalette();
}

// The palette: a host in a few keys

/** What the palette offers for what is typed: the hosts that fit, and what is typed itself as an address. */
function offered() {
  const typed = $("connect-input").value.trim();
  const found = listedHosts().filter((host) => fits(host, typed));
  const address = /^[^\s@]+(@[^\s@]+)?$/.test(typed) && !typed.startsWith("-") && !hosts.some((host) => host.name === typed);
  return { found, typed: address ? typed : null };
}

function drawPalette() {
  const { found, typed } = offered();
  const count = found.length + (typed ? 1 : 0);
  chosen = Math.max(0, Math.min(chosen, count - 1));
  const rows = found.map((host, at) => {
    const row = el("li", { className: `choice${at === chosen ? " on" : ""}` }, mark(host.name), el("span", { className: "title", textContent: host.name }), el("span", { className: "meta", textContent: connected.has(host.name) ? "Connected" : host.detail }));
    row.setAttribute("role", "option");
    row.setAttribute("aria-selected", String(at === chosen));
    row.addEventListener("click", () => take(host.name));
    return row;
  });
  if (typed) {
    const on = chosen === found.length;
    const row = el("li", { className: `choice typed${on ? " on" : ""}` }, el("span", { className: "kind" }, lent.icon("add")), el("span", { className: "title", textContent: `Connect to ${typed}` }), el("span", { className: "meta", textContent: "Not kept" }));
    row.setAttribute("role", "option");
    row.setAttribute("aria-selected", String(on));
    row.addEventListener("click", () => take(typed));
    rows.push(row);
  }
  hold($("connect-list"), ...rows);
  $("connect-note").hidden = count > 0;
  $("connect-note").textContent = listedHosts().length ? "No host fits. Type user@address." : "Type user@address.";
  $("connect-list").querySelector(".on")?.scrollIntoView({ block: "nearest" });
}

function take(host: string) {
  closeConnect();
  lent.connect(host);
}

/** Opens the palette, which connects to the host chosen in it. */
export function openConnect() {
  $("connect").hidden = false;
  $("connect-input").value = "";
  chosen = 0;
  drawPalette();
  $("connect-input").focus();
  checkHosts();
}

/** Puts the palette away. True when it was open. */
export function closeConnect() {
  const open = !$("connect").hidden;
  $("connect").hidden = true;
  return open;
}

// The page of Settings: every host, and the form that keeps one

const blank = (): Host => ({ name: "", address: "", port: null, folder: null, config: false, detail: "" });

/** Shows a host in the form of the Settings page: to change the one it is, or as a new one when `was` is null. */
function edit(host: Host, was: Host | null = host) {
  stopEditing();
  editing = { host, was };
  $("host-name").value = host.name;
  // What `ssh` itself knows of a host is shown, and changed in its own config.
  $("host-address").value = was?.config ? host.detail : host.address;
  $("host-port").value = host.port ? String(host.port) : "";
  $("host-folder").value = host.folder ?? "";
  lent.settings();
  drawPage();
  (was?.config ? $("host-folder") : $("host-name")).focus();
}

/** What a host last answered, as a line beneath it. */
function answer(host: Host) {
  const probe = probes.get(host.name);
  if (probe === "asking") return el("p", { className: "note", textContent: "Reaching it…" });
  if (!probe) return null;
  return el("p", { className: `note ${probe.reached ? "reached" : "refused"}`, textContent: said(probe) });
}

const said = (probe: Probe) => (probe.reached ? `Answered in ${probe.millis} ms${probe.system ? ` · ${probe.system}` : ""}` : probe.error ?? "It did not answer.");

async function test(host: Host) {
  probes.set(host.name, "asking");
  drawPage();
  const reply = await lent.ask("probe", { host: host.name }).catch((error) => ({ probe: { reached: false, millis: 0, system: null, error: String(error.message ?? error) } }));
  probes.set(host.name, reply.probe!);
  drawPage();
  // Out of Settings, nothing else shows the answer.
  if (!lent.inSettings()) lent.tell(reply.probe!.reached ? `${host.name}: ${said(reply.probe!).toLowerCase()}` : said(reply.probe!));
  checkHosts();
}

function drawPage() {
  const chip = (text: string) => el("span", { className: "chip plain", textContent: text });
  const row = (host: Host, tools: HTMLElement) => {
    const where = [host.detail === host.name ? "" : host.detail, host.folder].filter(Boolean).join(" · ");
    const name = el("h4", {}, mark(host.name), host.name, host.config && chip("ssh config"), host.password && chip("password"));
    const node = el("li", { className: `field host${host.hidden ? " out" : ""}` }, el("div", {}, name, where && el("p", { className: "note", textContent: where }), answer(host)), tools);
    node.dataset.host = host.name;
    return node;
  };
  const rows = listedHosts().map((host) => {
    const tools = el(
      "span",
      { className: "actions" },
      button("", "Connect", "New shell", () => lent.connect(host.name)),
      button("icon", lent.icon("monitor"), "Test", () => test(host)),
      button("icon", lent.icon("edit"), "Edit", () => edit(host)),
      button("icon delete", lent.icon("trash"), host.config ? "Hide" : "Delete", () => remove(host)),
      button("icon", lent.icon("more"), "More", (event) => offer(host, event.currentTarget as HTMLElement)),
    );
    const node = row(host, tools);
    node.addEventListener("contextmenu", (event) => {
      event.preventDefault();
      offer(host, node, { x: event.clientX, y: event.clientY });
    });
    return node;
  });
  const hidden = hosts.filter((host) => host.hidden);
  const back = (host: Host) => button("", "Show", "Back in the lists", () => lent.keep("save_host", { host: record(host, { hidden: false }) }));
  hold($("hosts-table"), ...rows, ...(revealed ? hidden.map((host) => row(host, el("span", { className: "actions" }, back(host)))) : []));
  $("hosts-none").hidden = rows.length > 0;
  $("hosts-hidden").hidden = !hidden.length;
  $("hosts-hidden").textContent = revealed ? "Hide hidden" : `${hidden.length} hidden`;

  const form = $("host-form");
  form.hidden = editing === null;
  if (editing === null) return;
  const { host, was } = editing;
  const fixed = Boolean(was?.config);
  $("host-form-title").textContent = !was ? "New host" : fixed ? `${host.name} · ssh config` : `Edit ${host.name}`;
  for (const id of ["host-name", "host-address", "host-port"] as const) $(id).disabled = fixed;
  const kept = Boolean(was?.password) && !forgetting;
  $("host-password").placeholder = kept ? "Kept in Keychain" : forgetting ? "Will be forgotten" : "Optional";
  $("host-forget").hidden = !kept;
}

async function save() {
  if (editing === null) return;
  const { was } = editing;
  const port = Number($("host-port").value);
  const typed = $("host-password").value;
  // A password typed is kept, one asked to be forgotten is, and else the one kept stays.
  const password = typed || (forgetting ? "" : undefined);
  const folder = $("host-folder").value;
  const host = was?.config ? record(was, { folder }) : { name: $("host-name").value, address: $("host-address").value, port: port || null, folder };
  if (await lent.keep("save_host", { host, was: was?.name ?? null, password })) stopEditing();
}

function stopEditing() {
  editing = null;
  forgetting = false;
  for (const id of ["host-name", "host-address", "host-port", "host-folder", "host-password"] as const) $(id).value = "";
  drawPage();
}

export function setupHosts(lend: Lent) {
  lent = lend;
  $("add-host").addEventListener("click", () => edit(blank(), null));
  $("host-new").addEventListener("click", () => edit(blank(), null));
  $("host-cancel").addEventListener("click", stopEditing);
  $("host-save").addEventListener("click", save);
  $("host-forget").addEventListener("click", () => {
    forgetting = true;
    drawPage();
  });
  $("hosts-hidden").addEventListener("click", () => {
    revealed = !revealed;
    drawPage();
  });
  $("host-form").addEventListener("keydown", (event) => {
    if (event.key !== "Enter") return;
    event.preventDefault();
    save();
  });
  $("connect").addEventListener("pointerdown", (event) => event.target === $("connect") && closeConnect());
  $("connect-input").addEventListener("input", () => {
    chosen = 0;
    drawPalette();
  });
  $("connect-input").addEventListener("keydown", (event) => {
    const { found, typed } = offered();
    const count = found.length + (typed ? 1 : 0);
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      chosen = (chosen + (event.key === "ArrowDown" ? 1 : -1) + count) % Math.max(count, 1);
      drawPalette();
    } else if (event.key === "Enter") {
      event.preventDefault();
      const host = found[chosen]?.name ?? typed;
      if (host) take(host);
    }
  });
  // A connection opens and closes without the page hearing of it.
  setInterval(() => document.hasFocus() && checkHosts(), STATUS);
  window.addEventListener("focus", checkHosts);
}
