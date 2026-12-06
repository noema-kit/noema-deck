// The command center, as in VS Code: ⇧⌘P runs any command by its name, the
// ones run last first, and ⌘P brings an open tab forward. Typing `>` first
// asks for commands.

import { $, el, hold, keep, kept } from "../shared/dom";

/** Something the center offers: a command, or an open tab. */
export interface Choice {
  id?: string; // A command's own name, by which the center remembers it was run.
  recent?: boolean; // Whether it was run lately, which puts it first.
  title: string;
  meta?: string;
  key?: string;
  mark?: Element | null;
  front?: boolean; // Whether it is the tab in front, which the center passes over at first.
  run(): unknown;
}

let offer: { tabs(): Choice[]; commands(): Choice[] };
let chosen = 0; // The row that Return takes.
let before: HTMLElement | null = null; // What had the keys, to give them back.
const RECENT = 12; // Commands remembered as run lately.
let recent: string[] = (() => {
  try {
    return (JSON.parse(kept("commands-recent") ?? "[]") as unknown[]).filter((id): id is string => typeof id === "string");
  } catch {
    return [];
  }
})(); // The commands run from the center, the last first.

/** The commands, those run lately first, the last first, and marked so. */
function commands() {
  const all = offer.commands();
  const lately = recent.flatMap((id) => all.filter((choice) => choice.id === id)).map((choice) => ({ ...choice, recent: true }));
  return [...lately, ...all.filter((choice) => !recent.includes(choice.id ?? ""))];
}

/** What fits what is typed: every word in the title or the line beside it. */
function found() {
  const typed = $("commands-input").value;
  const asks = typed.startsWith(">");
  const words = (asks ? typed.slice(1) : typed).toLowerCase().split(/\s+/).filter(Boolean);
  const all = asks ? commands() : offer.tabs();
  return { asks, choices: all.filter((choice) => words.every((word) => `${choice.title} ${choice.meta ?? ""}`.toLowerCase().includes(word))) };
}

function draw() {
  const { asks, choices } = found();
  chosen = Math.max(0, Math.min(chosen, choices.length - 1));
  hold(
    $("commands-list"),
    ...choices.map((choice, at) => {
      // The first of those run lately says so, and a line parts them from the rest, as in VS Code.
      const first = choice.recent && at === 0;
      const after = !choice.recent && choices[at - 1]?.recent;
      const row = el(
        "li",
        { className: `choice${at === chosen ? " on" : ""}${after ? " parted" : ""}` },
        choice.mark ? el("span", { className: "kind" }, choice.mark) : null,
        el("span", { className: "title", textContent: choice.title }),
        first ? el("span", { className: "meta lately", textContent: "recently used" }) : null,
        choice.meta ? el("span", { className: "meta", textContent: choice.meta }) : null,
        choice.key ? el("kbd", { textContent: choice.key }) : null,
      );
      row.setAttribute("role", "option");
      row.setAttribute("aria-selected", String(at === chosen));
      row.addEventListener("click", () => take(choice));
      return row;
    }),
  );
  $("commands-note").hidden = choices.length > 0;
  $("commands-note").textContent = asks ? "No command fits." : "No open tab fits. Type > for commands.";
  $("commands-list").querySelector(".on")?.scrollIntoView({ block: "nearest" });
}

function take(choice: Choice) {
  if (choice.id) {
    recent = [choice.id, ...recent.filter((id) => id !== choice.id)].slice(0, RECENT);
    keep("commands-recent", JSON.stringify(recent));
  }
  closeCommands();
  choice.run();
}

/** Opens the center on the commands, or on the open tabs. */
export function openCommands(commands: boolean) {
  if ($("commands").hidden) before = document.activeElement as HTMLElement | null;
  $("commands").hidden = false;
  $("commands-input").value = commands ? ">" : "";
  chosen = commands ? 0 : Math.max(0, offer.tabs().findIndex((tab) => !tab.front));
  draw();
  $("commands-input").focus();
}

/** Puts the center away, and gives the keys back. True when it was open. */
export function closeCommands() {
  if ($("commands").hidden) return false;
  $("commands").hidden = true;
  before?.focus();
  before = null;
  return true;
}

export function setupCommands(given: typeof offer) {
  offer = given;
  $("commands").addEventListener("pointerdown", (event) => event.target === $("commands") && closeCommands());
  $("commands-input").addEventListener("input", () => {
    chosen = 0;
    draw();
  });
  $("commands-input").addEventListener("keydown", (event) => {
    const { choices } = found();
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      chosen = (chosen + (event.key === "ArrowDown" ? 1 : -1) + choices.length) % Math.max(choices.length, 1);
      draw();
    } else if (event.key === "Enter" && !event.isComposing) {
      event.preventDefault();
      if (choices[chosen]) take(choices[chosen]);
    }
  });
}
