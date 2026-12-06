// The session list: the open sessions, then every domain as a folder holding
// its subdomains and then its own sessions, most recent first.

import { drawAgents } from "../settings/agents";
import { drawHosts, openConnect } from "../settings/hosts";
import { openSettings } from "../settings/settings";
import { $, button, type Child, el, keep, targetOf } from "../shared/dom";
import type { Domain, DomainId, Session } from "../shared/types";
import { menu, menuItem, menuRule } from "../shared/menu";
import { carriable } from "./carry";
import { addDomain, openNamer } from "./domains";
import { agentMark, icon } from "./icons";
import { tick } from "./moods";
import { openSession, openShell, showPane, stopPane } from "./panes";
import { ago, clicks, rename, typingIn } from "./rows";
import { beginSearch, hitOf, matches, phraseOf, saidLine, seek } from "./search";
import { paneName, readable, renamer, sessionMenu, unassign } from "./sessions";
import { run } from "./snapshot";
import { openStarter } from "./starter";
import { domainById, keyOf, map, type Pane, panes, type Part, PARTS, sessionByKey, shown, state } from "./state";
import { focus, freeLeft, freeRight, show, showList } from "./views";

/** What a row shows of a session, or of a shell, which has only a title and a folder. */
export type Listed = Session | { title: string; folder: string | null | undefined; domains: DomainId[]; host?: string; agent?: undefined; id?: undefined; updated?: undefined };

const REREAD = 10000; // Milliseconds between readings of the agents' sessions while some are open.
const SHOWN = 8; // Sessions a domain in the list shows before it offers the rest.
const PART_NAMES: Record<Part, string> = { open: "Open", hosts: "Hosts", tree: "Domains" };

/** One row of the list, `depth` steps in. */
function node(className: string, depth: number, ...children: Child[]) {
  const row = el("li", { className: `node ${className}`, tabIndex: 0 }, ...children);
  row.style.setProperty("--depth", String(depth));
  return row;
}

/**
 * A row for a session, or for a shell, given as a stand-in with only a title
 * and a folder. `pane` is where it is open, if it is. Its one tool closes the
 * pane in the open list, and leaves `domain` in the tree.
 */
function sessionNode(session: Listed, pane: Pane | undefined, depth: number, domain?: DomainId) {
  // The agent's sign, with a running session's state in its corner.
  const dot = el("span", { className: "dot idle" });
  pane?.dots.push(dot);
  const kind = el("span", { className: "kind" }, agentMark(session.agent, pane?.host), dot);
  const apply = renamer(pane, session.id ? session : undefined);
  const title = el("span", { className: "title", textContent: session.title });
  const meta = el("span", { className: "meta", textContent: session.updated ? ago(session.updated) : "" });
  const tools = el("span", { className: "tools" });
  // In the tree, an empty place where a domain's arrow would be keeps it in line with its sibling domains.
  const slot = domain === undefined ? null : el("span", { className: "mark" });
  const row = node("leaf", depth, slot, kind, title, meta, tools);
  // A row of the open list always has its pane, and a row of the tree a session its agent lists.
  const listed = session as Session;
  if (domain === undefined) tools.append(button("close", icon("close"), "Stop and close", () => stopPane(pane!)));
  else {
    if (readable(listed.agent, listed.host)) tools.append(button("", icon("chat"), "Read as a chat", () => openSession(listed, "tab", true)));
    tools.append(button("close", icon("close"), "Remove from this domain", () => unassign(domain, listed)));
  }
  row.classList.toggle("current", Boolean(pane) && state.view === "shell" && shown.includes(pane!));
  // A shell in the background takes its own colour, and says so to the pointer.
  row.classList.toggle("away", Boolean(pane?.away));
  const open = () => (pane ? showPane(pane) : openSession(listed));
  clicks(row, open, () => rename(title, apply));
  carriable(row, () => (pane ? { pane, session: sessionByKey(pane.key) } : { session: listed }));
  row.addEventListener("contextmenu", (event) => sessionMenu(event, session.id ? listed : sessionByKey(pane?.key), pane, title, domain));
  row.addEventListener("keydown", (event) => event.target === row && event.key === "Enter" && open());
  return row;
}

/** How the domains nest, and each one's own sessions, most recent first. */
function treeOf() {
  const { domains, links, sessions } = state.snapshot;
  const byName = (a: Domain, b: Domain) => a.name.localeCompare(b.name);
  const kids = new Map<DomainId, Domain[]>(domains.map((domain) => [domain.id, []]));
  const below = new Set<DomainId>();
  for (const [parent, child] of links) {
    kids.get(parent)?.push(domainById(child)!);
    below.add(child);
  }
  for (const list of kids.values()) list.sort(byName);
  const own = new Map<DomainId, Session[]>(domains.map((domain) => [domain.id, []]));
  for (const session of sessions) for (const id of session.domains) own.get(id)?.push(session);
  for (const list of own.values()) list.sort((a, b) => b.updated - a.updated);
  return { roots: domains.filter((domain) => !below.has(domain.id)).sort(byName), kids, own };
}

/** The path of every domain that holds something to unfold. */
function foldable({ roots, kids, own } = treeOf()) {
  const paths: string[] = [];
  const walk = (domain: Domain, path: string) => {
    if (kids.get(domain.id)!.length || own.get(domain.id)!.length) paths.push(path);
    for (const child of kids.get(domain.id)!) walk(child, `${path}/${child.id}`);
  };
  for (const root of roots) walk(root, `${root.id}`);
  return paths;
}

const revealing = new Set<string>(); // Paths of the domains just unfolded, whose rows slide out once.

/** Unfolds or folds the domains at `paths`, and keeps the choice for the next run. */
function unfold(paths: string[], open: boolean) {
  for (const path of paths) open ? state.unfolded.add(path) : state.unfolded.delete(path);
  keep("tree", JSON.stringify([...state.unfolded]));
  if (open) for (const path of paths) revealing.add(path);
  renderList();
}

/** The rows for a domain and, while it is unfolded, for what it holds. A search unfolds every domain and keeps what matches. */
function domainRows(tree: ReturnType<typeof treeOf>, domain: Domain, depth: number, path: string): HTMLElement[] {
  const kids = tree.kids.get(domain.id)!;
  const own = tree.own.get(domain.id)!;
  const searching = Boolean(state.query.trim());
  const inner = kids.flatMap((child) => domainRows(tree, child, depth + 1, `${path}/${child.id}`));
  const sessions = own.filter((session) => matches(session, state.query));
  const named = domain.name.toLowerCase().includes(phraseOf(state.query));
  if (searching && !named && !inner.length && !sessions.length) return [];

  const holds = kids.length + own.length > 0;
  const open = searching || state.unfolded.has(path);
  const mark = el("span", { className: "mark" }, holds ? icon("fold") : null);
  const kind = el("span", { className: "kind" }, icon(open && holds ? "folderOpen" : "folder"));
  const title = el("span", { className: "title", textContent: domain.name });
  const count = domain.sessions.length;
  const meta = el("span", { className: "meta", textContent: count ? String(count) : "" });
  const tools = el(
    "span",
    { className: "tools" },
    button("", icon("locate"), "Show on the map", () => {
      show("map");
      focus(domain.id);
    }),
    button("", icon("add"), "New session here", () => openStarter(row, domain.id)),
  );
  const row = node(`domain${open ? "" : " folded"}${count ? "" : " empty"}`, depth, mark, kind, title, meta, tools);
  Object.assign(row.dataset, { domain: domain.id, path });
  row.setAttribute("role", "treeitem");
  if (holds) row.setAttribute("aria-expanded", String(open));
  row.title = `${domain.name}\nDouble-click to rename`;
  row.classList.toggle("current", state.view === "map" && state.focus === domain.id);
  const toggle = () => holds && !searching && unfold([path], !open);
  row.addEventListener("click", (event) => event.detail < 2 && !targetOf(event).closest("button, input") && toggle());
  row.addEventListener("dblclick", (event) => {
    if (targetOf(event).closest("button, input")) return;
    // The first click folded or unfolded the domain and drew the tree again,
    // so the fold goes back and the name is typed in the row now drawn.
    if (holds && !searching) unfold([path], !state.unfolded.has(path));
    const now = $("tree").querySelector<HTMLElement>(`[data-path="${path}"] .title`) ?? title;
    rename(now, (name) => run("rename_domain", { domain: domain.id, name }));
  });
  row.addEventListener("keydown", (event) => {
    if (event.target !== row) return;
    if (event.key === "Enter" || (event.key === "ArrowRight" && !open) || (event.key === "ArrowLeft" && open)) toggle();
  });
  if (!open) return [row];

  const all = searching || state.more.has(path) || sessions.length <= SHOWN + 1;
  const leaves = (all ? sessions : sessions.slice(0, SHOWN)).flatMap((session) => {
    const pane = panes.find((item) => item.key === keyOf(session));
    const row = sessionNode(session, pane, depth + 1, domain.id);
    const hit = hitOf(session, state.query);
    if (!hit) return row;
    // What was said goes on a row of its own beneath, which opens the session too.
    const line = node("quote", depth + 1, saidLine(hit, 8));
    line.tabIndex = -1;
    line.addEventListener("click", () => row.click());
    return [row, line];
  });
  if (!all) {
    const more = node("more", depth + 1, el("span", { className: "mark" }), el("span", { className: "kind" }), el("span", { className: "title", textContent: `${sessions.length - SHOWN} more` }));
    const showAll = () => {
      state.more.add(path);
      renderList();
    };
    more.addEventListener("click", showAll);
    more.addEventListener("keydown", (event) => event.key === "Enter" && showAll());
    leaves.push(more);
  }
  if (revealing.has(path)) for (const shown of [...inner, ...leaves]) shown.classList.add("enter");
  return [row, ...inner, ...leaves];
}

let agentsDrawn = ""; // The agents Settings › Agents last drew.

export function renderList() {
  if (typingIn("list")) return;
  const { domains } = state.snapshot;
  for (const pane of panes) pane.dots = [];
  const open = panes.flatMap((pane) => {
    const session: Listed = sessionByKey(pane.key) ?? { title: paneName(pane), folder: pane.folder, domains: [] };
    return matches(session, state.query) ? [sessionNode(session, pane, 0)] : [];
  });
  const tree = treeOf();
  const rows = tree.roots.flatMap((root) => domainRows(tree, root, 0, `${root.id}`));
  const hosts = drawHosts(state.snapshot.hosts, state.query);
  // Settings › Agents is drawn again only when the agents changed.
  const agents = JSON.stringify(state.snapshot.agents);
  if (agents !== agentsDrawn) drawAgents(JSON.parse((agentsDrawn = agents)));

  // Drawing the tree again replaces the row the keyboard was on, so the keyboard moves to the row drawn in its place.
  const held = document.activeElement?.closest?.<HTMLElement>("#tree .node")?.dataset.path;
  $("open-list").replaceChildren(...open);
  $("tree").replaceChildren(...rows);
  revealing.clear();
  if (held) $("tree").querySelector<HTMLElement>(`[data-path="${held}"]`)?.focus();
  // A folded part keeps its heading, with how much it holds.
  for (const [section, list, count] of [["open", "open-list", open.length], ["hosts", "host-list", hosts], ["tree", "tree", domains.length]] as const) {
    const folded = state.folded.has(section);
    const head = partNodes[section].querySelector(".fold")!;
    $(list).hidden = folded;
    head.setAttribute("aria-expanded", String(!folded));
    head.parentElement!.classList.toggle("folded", folded);
    head.querySelector("small")!.textContent = folded && count ? String(count) : "";
  }
  $("open-head").hidden = !open.length;
  $("hosts-head").hidden = !hosts && !!state.query.trim();
  $("tree-head").hidden = !rows.length && !!state.query.trim();
  let note = "";
  if (!domains.length) note = "Double-click the map, or press +, to add a domain.";
  else if (!open.length && !rows.length && !hosts) note = "Nothing matches.";
  $("list-note").textContent = note;

  // The button unfolds every domain, or folds them all once every one is unfolded.
  const paths = foldable(tree);
  const every = paths.length > 0 && paths.every((path) => state.unfolded.has(path));
  const label = every ? "Fold every domain" : "Unfold every domain";
  $("fold-tree").replaceChildren(icon(every ? "foldAll" : "unfoldAll"));
  Object.assign($("fold-tree"), { title: label });
  $("fold-tree").setAttribute("aria-label", label);
  tick();
}

// The list's parts: what is open, the hosts and the domains. A person puts
// them in the order they like, by dragging a heading or from its menu, and
// takes out a part they do not use.
const partNodes = Object.fromEntries(PARTS.map((part) => [part, document.querySelector<HTMLElement>(`#list-body [data-part="${part}"]`)!])) as Record<Part, HTMLElement>;

/** The parts as kept: in their order, a part this Deck added since at the end, and those taken out. */
export function partsFrom(text: string | null) {
  const saved: { order?: unknown; hidden?: unknown } = JSON.parse(text ?? "{}") ?? {};
  const known = (list: unknown) => (Array.isArray(list) ? list.filter((item): item is Part => PARTS.includes(item)) : []);
  return { order: [...new Set([...known(saved.order), ...PARTS])], hidden: new Set(known(saved.hidden)) };
}

/** Puts the parts in their order, without those taken out, and says how many those are. A part that changes place glides there. */
export function arrangeParts() {
  const nodes = state.parts.order.map((part) => partNodes[part]);
  const before = nodes.map((node) => (node.hidden ? null : node.getBoundingClientRect().top));
  for (const [at, node] of nodes.entries()) {
    node.hidden = state.parts.hidden.has(state.parts.order[at]);
    $("parts-hidden").before(node);
  }
  $("parts-hidden").hidden = !state.parts.hidden.size;
  $("parts-hidden").textContent = `${state.parts.hidden.size} hidden`;
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  for (const [at, node] of nodes.entries()) {
    const moved = node.hidden || before[at] === null ? 0 : before[at] - node.getBoundingClientRect().top;
    if (moved) node.animate([{ transform: `translateY(${moved}px)` }, { transform: "none" }], { duration: 180, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)" });
  }
}

/** Changes the parts' order or which are taken out, and keeps that for the next run. */
function setParts(change: (parts: typeof state.parts) => void) {
  change(state.parts);
  keep("parts", JSON.stringify({ order: state.parts.order, hidden: [...state.parts.hidden] }));
  arrangeParts();
}

/** Moves a part to stand before the part `before`, or last. */
function movePart(part: Part, before: Part | null) {
  setParts((parts) => {
    const order = parts.order.filter((item) => item !== part);
    order.splice(before ? order.indexOf(before) : order.length, 0, part);
    parts.order = order;
  });
}

/** The parts in sight, in their order: not taken out, and not empty of everything, as Open is with nothing open. */
const partsInSight = () => state.parts.order.filter((part) => partNodes[part].offsetHeight > 0);

/** What can be done with the list's parts, as a menu: move the one under the pointer, take any out or bring it back, and put all as they were. */
function offerParts(anchor: HTMLElement, point?: { x: number; y: number }, part?: Part) {
  const seen = partsInSight();
  const at = part ? seen.indexOf(part) : -1;
  const up = at > 0 ? menuItem("Move up", () => movePart(part!, seen[at - 1])) : null;
  const down = at >= 0 && at < seen.length - 1 ? menuItem("Move down", () => movePart(part!, seen[at + 2] ?? null)) : null;
  const toggle = (item: Part) => setParts((parts) => void (parts.hidden.delete(item) || parts.hidden.add(item)));
  const changed = state.parts.hidden.size > 0 || state.parts.order.join() !== PARTS.join();
  const reset = () => setParts((parts) => Object.assign(parts, { order: [...PARTS], hidden: new Set<Part>() }));
  menu(
    anchor,
    [
      up,
      down,
      up || down ? menuRule() : null,
      ...state.parts.order.map((item) => menuItem(PART_NAMES[item], () => toggle(item), { on: !state.parts.hidden.has(item) })),
      changed ? menuRule() : null,
      changed ? menuItem("Reset", reset) : null,
    ],
    point,
  );
}

let dropping = false; // Whether a part was dropped just now, by a press that must not fold it too.
for (const part of PARTS) {
  const node = partNodes[part];
  const head = node.querySelector("h3")!;
  // A click on its name folds the part.
  node.querySelector(".fold")!.addEventListener("click", () => {
    if (!state.folded.delete(part)) state.folded.add(part);
    keep("sections", JSON.stringify([...state.folded]));
    renderList();
  });
  head.addEventListener("contextmenu", (event) => {
    event.preventDefault();
    offerParts(head, { x: event.clientX, y: event.clientY }, part);
  });
  const more = head.querySelector<HTMLElement>(".more")!;
  more.addEventListener("click", () => offerParts(more, undefined, part));
  // A heading dragged up or down moves its part. A press that goes nowhere is a click, which folds it.
  head.addEventListener("pointerdown", (pressed) => {
    if (pressed.button !== 0 || targetOf(pressed).closest("button:not(.fold)")) return;
    const held = new AbortController();
    let lands: Part | null | undefined; // The part it would stand before, null for last, and undefined until it is dragged.
    const mark = (target?: Part | null) => {
      const last = partsInSight().filter((item) => item !== part).at(-1);
      for (const item of PARTS) {
        partNodes[item].classList.toggle("before", item === target);
        partNodes[item].classList.toggle("after", target === null && item === last);
      }
    };
    const move = (event: PointerEvent) => {
      if (lands === undefined && Math.abs(event.clientY - pressed.clientY) < 6) return;
      if (lands === undefined) {
        node.classList.add("moving");
        $("cover").hidden = false;
      }
      // It lands before the first other part whose middle is below the pointer.
      const below = (item: Part) => event.clientY < (partNodes[item].getBoundingClientRect().top + partNodes[item].getBoundingClientRect().bottom) / 2;
      lands = partsInSight().find((item) => item !== part && below(item)) ?? null;
      mark(lands);
    };
    const stop = (event: PointerEvent) => {
      held.abort();
      node.classList.remove("moving");
      $("cover").hidden = true;
      mark();
      if (lands === undefined) return;
      // The click of this press comes next, before anything waiting does.
      dropping = true;
      setTimeout(() => (dropping = false));
      if (event.type === "pointerup") movePart(part, lands);
    };
    for (const type of ["pointermove", "pointerup", "pointercancel"] as const) document.addEventListener(type, type === "pointermove" ? move : stop, { signal: held.signal });
  });
  // The click that ends a drag is not one on the heading.
  head.addEventListener("click", (event) => dropping && event.stopPropagation(), true);
}
$("parts-hidden").addEventListener("click", () => offerParts($("parts-hidden")));
$("list-body").addEventListener("contextmenu", (event) => {
  if (event.target !== $("list-body") && event.target !== $("list-note")) return;
  event.preventDefault();
  offerParts($("list-body"), { x: event.clientX, y: event.clientY });
});

$("list-body").addEventListener("scroll", () => $("list-body").classList.toggle("scrolled", $("list-body").scrollTop > 0), { passive: true });

$("fold-tree").addEventListener("click", () => {
  const paths = foldable();
  const every = paths.every((path) => state.unfolded.has(path));
  state.more.clear();
  unfold(every ? [...state.unfolded] : paths, !every);
});

$("add-root").addEventListener("click", () => {
  const box = $("add-root").getBoundingClientRect();
  const position = map.toWorld((freeLeft() + freeRight()) / 2, innerHeight / 2);
  openNamer(box.right + 8, box.top - 4, (text) => addDomain(text, { position }));
});

// While sessions run, their agents name them and store new ones, so the list
// reads them again now and then, as it does whenever the window comes back.
setInterval(() => panes.some((pane) => pane.key) && document.hasFocus() && run("refresh"), REREAD);

$("list-search").addEventListener("input", () => {
  state.query = $("list-search").value;
  renderList();
  seek(state.query, renderList);
});
$("list-search").addEventListener("focus", beginSearch);

$("toggle-list").addEventListener("click", () => showList(!state.listed));
$("new-session").addEventListener("click", () => openStarter($("new-session")));
$("new-shell").addEventListener("click", () => openShell());
$("connect-host").addEventListener("click", () => openConnect());

$("show-settings").addEventListener("click", () => openSettings());
$("show-profile").addEventListener("click", () => openSettings("profile"));
