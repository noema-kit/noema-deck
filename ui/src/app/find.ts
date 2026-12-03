// Finding text in a pane, in a bar over it, as in Terminal and iTerm2.

import { groundOf, look } from "../settings/theme";
import { button, el } from "../shared/dom";
import { mac } from "../shared/keys";
import { channels, HEX } from "../terminal/turn";
import { icon } from "./icons";
import type { TermPane } from "./state";

/**
 * The bar ⌘F opens over a pane, as in Terminal and iTerm2. It finds as you
 * type, ignoring case unless the text has a capital; ⏎ and ⌘G go to the next
 * match, with ⇧ to the one before, and ⎋ closes it.
 */
export function findBar(pane: TermPane) {
  const input = el("input", { type: "text", placeholder: "Find", spellcheck: false, autocomplete: "off" });
  input.setAttribute("aria-label", "Find in the pane");
  const count = el("span", { className: "count" });
  const node = el(
    "div",
    { className: "find", hidden: true },
    input,
    count,
    button("", icon("previous"), "Previous match (⇧⏎)", () => seekIn(pane, -1)),
    button("", icon("fold"), "Next match (⏎)", () => seekIn(pane, 1)),
    button("", icon("close"), "Close (⎋)", () => closeFind(pane)),
  );
  // While an input method composes, its keys and text are its own until it is done.
  input.addEventListener("input", (event) => !event.isComposing && seekIn(pane, 1, true));
  input.addEventListener("compositionend", () => seekIn(pane, 1, true));
  input.addEventListener("keydown", (event) => {
    const again = event.key === "Enter" || (event.code === "KeyG" && (mac ? event.metaKey : event.ctrlKey));
    if (event.isComposing || (event.key !== "Escape" && !again)) return;
    event.preventDefault();
    event.stopPropagation();
    if (again) seekIn(pane, event.shiftKey ? -1 : 1);
    else closeFind(pane);
  });
  pane.search.onDidChangeResults(({ resultIndex, resultCount }) => {
    count.textContent = !input.value ? "" : resultCount ? `${resultIndex + 1}/${resultCount}` : "No results";
  });
  return { node, input, count };
}

export function openFind(pane: TermPane) {
  pane.find.node.hidden = false;
  pane.find.input.focus();
  pane.find.input.select();
  if (pane.find.input.value) seekIn(pane, 1, true);
}

function closeFind(pane: TermPane) {
  pane.find.node.hidden = true;
  pane.search.clearDecorations();
  pane.term.focus();
}

/** Goes to the next match, `by` 1, or the one before, -1. As one types, the match under way grows instead. */
function seekIn(pane: TermPane, by: number, incremental = false) {
  const { input, node, count } = pane.find;
  const text = input.value;
  node.classList.remove("missing");
  if (!text) {
    pane.search.clearDecorations();
    count.textContent = "";
    return;
  }
  const decorations = findColours();
  // The add-on keeps the marks it drew for the same text, in the colours of the last look.
  if (JSON.stringify(decorations) !== pane.find.colours) pane.search.clearDecorations();
  pane.find.colours = JSON.stringify(decorations);
  const options = { caseSensitive: /\p{Lu}/u.test(text), incremental, decorations };
  const found = by < 0 ? pane.search.findPrevious(text, options) : pane.search.findNext(text, options);
  node.classList.toggle("missing", !found);
}

/**
 * Colours for the matches: the theme's accent mixed into the terminal's
 * ground, faint for every match and stronger for the current one, so the
 * text stays readable. xterm.js takes only solid colours here.
 */
function findColours() {
  const ground = groundOf(look);
  const accent = getComputedStyle(document.documentElement).getPropertyValue("--accent").trim();
  const [from, to] = HEX.test(ground ?? "") && HEX.test(accent) ? [ground!, accent] : ["#000000", "#808080"];
  const [base, tint] = [channels(from), channels(to)];
  const mix = (share: number) => `#${base.map((value, at) => Math.round(value + (tint[at] - value) * share).toString(16).padStart(2, "0")).join("")}`;
  return { matchBackground: mix(0.22), matchOverviewRuler: to, activeMatchBackground: mix(0.45), activeMatchBorder: to, activeMatchColorOverviewRuler: to };
}
