// The domain panel beside the map: the focused domain's name, its parents and
// subdomains, and its sessions.

import { $, button, el, targetOf } from "../shared/dom";
import type { Domain, DomainId, MissingSession, Session, SessionKey } from "../shared/types";
import { carriable } from "./carry";
import { addDomain, openNamer } from "./domains";
import { agentMark, agentName } from "./icons";
import { openSession } from "./panes";
import { openPicker } from "./picker";
import { ago, chips, fillRows, rename, type Row, shownOf, typingIn, type Wanted } from "./rows";
import { renamer, sessionMenu, unassign } from "./sessions";
import { run } from "./snapshot";
import { openStarter } from "./starter";
import { domainById, keyOf, panes, state } from "./state";
import { focus } from "./views";

function sessionRow(session: Session, domain: DomainId) {
  const title = el("div", { className: "title", textContent: session.title });
  const tools = el("div", { className: "tools" }, button("open", "Open", "Open in a terminal", () => openSession(session)));
  if (session.domains.includes(domain)) tools.append(removeButton(domain, session));
  const folder = el("div", { className: "folder", title: `${agentName(session)} · ${session.folder ?? "No folder"}` }, agentMark(session.agent), session.folder ?? "No folder");
  const when = el("div", { className: "when", textContent: ago(session.updated) });
  const row: Row = el("li", { className: "session" }, title, tools, folder, when, chips(session, domain));
  row.addEventListener("dblclick", (event) => !targetOf(event).closest("button, input") && rename(title, renamer(null, session)));
  row.addEventListener("contextmenu", (event) => sessionMenu(event, session, panes.find((pane) => pane.key === keyOf(session)), title, session.domains.includes(domain) ? domain : undefined));
  carriable(row, () => ({ session, assignOnly: true }));
  row.mark = () => (when.textContent = ago(session.updated));
  return row;
}

function removeButton(domain: DomainId, session: SessionKey) {
  return button("remove", "×", "Remove from this domain", () => unassign(domain, session));
}

function linkRow(label: string, domains: Domain[], unlink: (id: DomainId) => unknown) {
  const chips = domains.map((domain) => {
    const go = button("go", domain.name, `Go to ${domain.name}`, () => focus(domain.id));
    const drop = button("drop", "×", `Unlink ${domain.name}`, () => unlink(domain.id));
    return el("span", { className: "chip" }, go, drop);
  });
  return el("div", { className: "link-row" }, label, ...chips);
}

export function renderPanel() {
  if (typingIn("panel")) return;
  const domain = domainById(state.focus);
  $("panel").hidden = !domain || state.view !== "map";
  document.body.classList.toggle("focused", !$("panel").hidden);
  if (!domain) return;
  const { links, sessions, missing } = state.snapshot;
  if (document.activeElement !== $("domain-name")) $("domain-name").value = domain.name;
  $("delete-domain").textContent = "Delete";
  $("nested").checked = state.nested;

  const parents = links.filter(([, child]) => child === domain.id).map(([id]) => domainById(id)!);
  const children = links.filter(([id]) => id === domain.id).map(([, id]) => domainById(id)!);
  const rows = [];
  if (parents.length) {
    rows.push(linkRow("Parents", parents, (id) => run("unlink", { parent: id, child: domain.id })));
  }
  if (children.length) {
    rows.push(linkRow("Subdomains", children, (id) => run("unlink", { parent: domain.id, child: id })));
  }
  $("domain-links").replaceChildren(...rows);

  const all = new Set(domain.sessions.map(keyOf));
  const here = (session: Session | MissingSession) => session.domains.includes(domain.id);
  const shown = state.nested ? (session: Session | MissingSession) => all.has(keyOf(session)) : here;
  const count = sessions.filter(here).length + missing.filter(here).length;
  $("domain-meta").textContent =
    domain.sessions.length === count
      ? `${count} ${count === 1 ? "session" : "sessions"}`
      : `${count} here, ${domain.sessions.length} with subdomains`;
  const gone = (session: MissingSession) => {
    const text = `Missing session ${session.id.slice(0, 8)}`;
    const tools = here(session) && el("div", { className: "tools" }, removeButton(domain.id, session));
    return el("li", { className: "session missing" }, el("div", { className: "title", textContent: text }), tools);
  };
  fillRows($("domain-sessions"), [
    ...sessions.filter(shown).map((session): Wanted => [shownOf(session, domain.id), () => sessionRow(session, domain.id)]),
    ...missing.filter(shown).map((session): Wanted => [shownOf(session, domain.id, "missing"), () => gone(session)]),
  ]);
}

$("domain-name").addEventListener("change", async () => {
  const renamed = await run("rename_domain", { domain: state.focus, name: $("domain-name").value });
  if (!renamed) $("domain-name").value = domainById(state.focus)?.name ?? "";
});

$("domain-name").addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    // Escape puts the name back, and only a second one closes the panel.
    event.stopPropagation();
    $("domain-name").value = domainById(state.focus)?.name ?? "";
  }
  if (event.key === "Enter" || event.key === "Escape") $("domain-name").blur();
});

$("close-panel").addEventListener("click", () => focus(null));
$("start-here").addEventListener("click", () => openStarter($("start-here"), state.focus));
$("add-existing").addEventListener("click", () => openPicker());

$("add-subdomain").addEventListener("click", () => {
  const box = $("add-subdomain").getBoundingClientRect();
  const parent = state.focus;
  openNamer(box.left, box.top - 44, (text) => addDomain(text, { parent }));
});

$("delete-domain").addEventListener("click", (event) => {
  if (event.detail > 1) return;
  if ($("delete-domain").textContent === "Delete") $("delete-domain").textContent = "Confirm delete";
  else run("delete_domain", { domain: state.focus });
});

$("nested").addEventListener("change", () => {
  state.nested = $("nested").checked;
  renderPanel();
});
