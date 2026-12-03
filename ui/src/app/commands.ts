// The command center, as in VS Code: ⇧⌘P runs any command by its name, and
// ⌘P brings an open tab forward. Typing `>` first asks for commands.

import { $, el, hold } from "../shared/dom";

/** Something the center offers: a command, or an open tab. */
export interface Choice {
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

/** What fits what is typed: every word in the title or the line beside it. */
function found() {
  const typed = $("commands-input").value;
  const asks = typed.startsWith(">");
  const words = (asks ? typed.slice(1) : typed).toLowerCase().split(/\s+/).filter(Boolean);
  const all = asks ? offer.commands() : offer.tabs();
  return { asks, choices: all.filter((choice) => words.every((word) => `${choice.title} ${choice.meta ?? ""}`.toLowerCase().includes(word))) };
}

function draw() {
  const { asks, choices } = found();
  chosen = Math.max(0, Math.min(chosen, choices.length - 1));
  hold(
    $("commands-list"),
    ...choices.map((choice, at) => {
      const row = el(
        "li",
        { className: `choice${at === chosen ? " on" : ""}` },
        choice.mark ? el("span", { className: "kind" }, choice.mark) : null,
        el("span", { className: "title", textContent: choice.title }),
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
