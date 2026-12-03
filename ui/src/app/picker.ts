// Adding sessions from the agents' history to the focused domain.

import { $, el } from "../shared/dom";
import type { DomainId } from "../shared/types";
import { agentChoice, agentMark, agentName } from "./icons";
import { ago, chips, fillRows, shownOf, type Wanted } from "./rows";
import { beginSearch, hitOf, matches, saidLine, seek } from "./search";
import { run } from "./snapshot";
import { domainById, keyOf, refOf, sessionByKey, state } from "./state";

let pickTo: DomainId | null = null; // The domain the history picker adds sessions to.

/** Lists the agents' sessions to add to `domain`, the focused one unless named. */
export function openPicker(domain = state.focus) {
  pickTo = domain;
  state.picked.clear();
  $("picker-search").value = "";
  state.pickAgent = null;
  agentChoice($("picker-agent"), { agent: null }, ({ agent }) => {
    state.pickAgent = agent;
    renderPicker();
  }, "All");
  $("picker").hidden = false;
  renderPicker();
  $("picker-search").focus();
}

export function closePicker() {
  $("picker").hidden = true;
}

export function renderPicker() {
  const domain = pickTo === null ? undefined : domainById(pickTo);
  if (!domain) return closePicker();
  $("picker-title").textContent = `Add sessions to ${domain.name}`;
  const query = $("picker-search").value;
  const rows = state.snapshot.sessions
    .filter((session) => !session.domains.includes(domain.id) && (!state.pickAgent || session.agent === state.pickAgent) && matches(session, query))
    .map((session): Wanted => {
      const hit = hitOf(session, query);
      return [shownOf(session, hit), () => {
        const key = keyOf(session);
        const title = el("div", { className: "title", textContent: session.title, title: session.title });
        const when = el("div", { className: "when", textContent: ago(session.updated) });
        const folder = el("div", { className: "folder", title: agentName(session) }, agentMark(session.agent), session.folder ?? "No folder");
        const row = el("li", { className: "session pick", tabIndex: 0 }, title, when, folder, hit && saidLine(hit), chips(session));
        row.setAttribute("role", "option");
        const mark = () => {
          when.textContent = ago(session.updated);
          row.classList.toggle("selected", state.picked.has(key));
          row.setAttribute("aria-selected", String(state.picked.has(key)));
        };
        const tick = () => {
          if (!state.picked.delete(key)) state.picked.add(key);
          mark();
          countPicked();
        };
        row.addEventListener("click", tick);
        row.addEventListener("keydown", (event) => {
          if (event.key !== " " && event.key !== "Enter") return;
          event.preventDefault();
          tick();
        });
        return Object.assign(row, { mark });
      }];
    });
  fillRows($("picker-list"), rows);
  $("picker-note").textContent = rows.length ? "" : "No session matches.";
  countPicked();
}

function countPicked() {
  $("picker-add").textContent = state.picked.size ? `Add ${state.picked.size}` : "Add";
  $("picker-add").disabled = !state.picked.size;
}

$("picker-search").addEventListener("input", () => {
  renderPicker();
  seek($("picker-search").value, renderPicker);
});
$("picker-search").addEventListener("focus", beginSearch);
$("picker-cancel").addEventListener("click", closePicker);
$("picker").addEventListener("pointerdown", (event) => event.target === $("picker") && closePicker());

$("picker").addEventListener("submit", async (event) => {
  event.preventDefault();
  const sessions = [...state.picked].map((key) => sessionByKey(key)).filter((session) => session !== undefined).map(refOf);
  if (await run("assign", { domain: pickTo, sessions })) closePicker();
});
