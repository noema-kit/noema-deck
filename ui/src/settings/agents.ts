// Agents: those a person names in Settings, each run by a command that
// speaks the Agent Client Protocol. Their sessions run as chats, and the
// core keeps them, as it cannot read their records.

import { $, button, el, hold } from "../shared/dom";
import type { Named } from "../shared/types";

/** What the page lends this file. */
interface Lent {
  /** Keeps these as the named agents. True when the core did; a refusal is shown by the page. */
  keep: (agents: Named[]) => Promise<boolean>;
  icon: (name: "edit" | "trash") => SVGElement;
  /** The mark of an agent named in Settings. */
  mark: () => SVGElement;
}

let lent: Lent;
let named: Named[] = [];
/** The agent in the form, by its place, or a new one at the end. Null while the form is closed. */
let editing: number | null = null;

/** Takes the agents the core keeps, and draws the page. */
export function drawAgents(now: Named[]) {
  named = now;
  if (editing !== null && editing > named.length) editing = null;
  const rows = named.map((agent, at) => {
    const remove = () => {
      // The form keeps to the agent it holds, which may move up a place, or closes with the one deleted.
      if (editing === at) editing = null;
      else if (editing !== null && editing > at) editing -= 1;
      return lent.keep(named.filter((_, other) => other !== at));
    };
    const tools = el("span", { className: "actions" }, button("icon", lent.icon("edit"), "Edit", () => edit(at)), button("icon delete", lent.icon("trash"), "Delete", remove));
    const head = el("h4", {}, el("span", { className: "kind" }, lent.mark()), agent.name);
    return el("li", { className: "field host" }, el("div", {}, head, el("p", { className: "note", textContent: agent.command })), tools);
  });
  hold($("agents-table"), ...rows);
  $("agents-none").hidden = rows.length > 0;
  $("agent-form").hidden = editing === null;
  $("agent-form-title").textContent = editing === null || editing === named.length ? "New agent" : `Edit ${named[editing].name}`;
}

function edit(at: number) {
  editing = at;
  $("agent-name").value = named[at]?.name ?? "";
  $("agent-command").value = named[at]?.command ?? "";
  drawAgents(named);
  $("agent-name").focus();
}

async function save() {
  if (editing === null) return;
  const agent = { name: $("agent-name").value, command: $("agent-command").value };
  const agents = editing < named.length ? named.map((other, at) => (at === editing ? agent : other)) : [...named, agent];
  if (await lent.keep(agents)) stop();
}

function stop() {
  editing = null;
  drawAgents(named);
}

export function setupAgents(lend: Lent) {
  lent = lend;
  $("agent-new").addEventListener("click", () => edit(named.length));
  $("agent-save").addEventListener("click", save);
  $("agent-cancel").addEventListener("click", stop);
  for (const id of ["agent-name", "agent-command"] as const) $(id).addEventListener("keydown", (event) => event.key === "Enter" && (event.preventDefault(), save()));
}
