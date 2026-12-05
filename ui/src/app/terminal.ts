// A pane's terminal: what its program writes, copied to it; what is typed,
// sent on, with the wheel and the keys a Mac terminal sends; and which
// terminals draw on the graphics card.

import { WebglAddon } from "@xterm/addon-webgl";
import type { Terminal } from "@xterm/xterm";
import { checkHosts } from "../settings/hosts";
import { look } from "../settings/theme";
import { mac } from "../shared/keys";
import type { PaneReply } from "../shared/types";
import { type CompositionHelper, coreOf } from "../terminal/xterm";
import { asDrawn } from "./dress";
import { seen } from "./moods";
import { closePane } from "./panes";
import { holdRedraw, placeOf, REDRAW, showRedraw, waitRedraw } from "./redraw";
import { paneCall, tauri } from "./requests";
import { type Pane, panes, shown, state, type TermPane, timing } from "./state";
import { arrange } from "./tiling";
import { watchTyped } from "./typed";

/**
 * How many terminals keep drawing on the graphics card, unless more are in
 * sight: those in sight, then the last seen, so coming back to one is
 * instant. Each holds a context of its own with its glyphs as pictures, tens
 * of megabytes, so the rest give theirs back and take one again when they show.
 */
const DRAWERS = 4;
let lastSeen: TermPane[] = []; // The terminals that showed, the last first.

/**
 * Draws the terminals in sight on the graphics card, which keeps a busy one
 * smooth. Without it, or when the card takes the context back, a terminal
 * draws as plain elements. One behind its chat or another tab, or in another
 * view, needs neither until it shows.
 */
export function drawers() {
  const inSight = state.view === "shell" ? (shown as TermPane[]).filter((pane) => !pane.body.hidden) : [];
  lastSeen = [...inSight, ...lastSeen.filter((pane) => !inSight.includes(pane) && panes.includes(pane))];
  lastSeen.forEach((pane, at) => {
    if (at >= Math.max(DRAWERS, inSight.length)) {
      pane.drawer?.dispose();
      if (pane.drawer) pane.drawer = undefined;
      return;
    }
    if (pane.drawer !== undefined) return;
    try {
      const drawer = new WebglAddon();
      drawer.onContextLoss(() => {
        drawer.dispose();
        pane.drawer = null;
      });
      pane.term.loadAddon(drawer);
      pane.drawer = drawer;
    } catch {
      pane.drawer = null;
    }
  });
}

/** The text a pane's terminal holds, for the self-test: the pane given, or one of those shown, by its place. */
export function screenText(of: Pane | number = 0) {
  const buffer = ((typeof of === "number" ? shown[of] : of) as TermPane | undefined)?.term.buffer.active;
  if (!buffer) return "";
  const lines = Array.from({ length: buffer.length }, (_, row) => buffer.getLine(row)?.translateToString(true) ?? "");
  return lines.join("\n");
}

/** Sends text to a pane's process as if typed. Keystrokes go one after another, so they arrive in the order typed. */
export function type(pane: TermPane, data: string) {
  if (pane.replaying) return;
  pane.sent = pane.sent.then(() => paneCall("write", { pane: pane.id, data })).catch(() => {});
  watchTyped(pane, data);
}

/**
 * Scrolls a program that draws its own screen, as Claude Code and Codex do, by
 * as many lines as the wheel moved, as a native terminal does. xterm.js sends
 * such a program at most one step per wheel event, however far it turned, and
 * shrinks small turns further, so a long transcript crawls under a trackpad.
 * A program asks for the wheel as mouse reports, or else takes it as arrow
 * keys on the alternate screen. The scrollback of a shell stays xterm.js's.
 * Returns whether xterm.js should handle the event after all.
 */
export function wheel(pane: TermPane, event: WheelEvent) {
  const { term } = pane;
  const core = coreOf(term);
  const mouse = term.modes.mouseTrackingMode !== "none";
  const cell = core?._renderService?.dimensions?.css?.cell?.height;
  if ((!mouse && term.buffer.active.type === "normal") || event.shiftKey || !event.deltaY || !cell) return true;
  event.preventDefault();
  const lines = [event.deltaY / cell, event.deltaY, event.deltaY * term.rows][event.deltaMode];
  // What is left of a line is carried to the next event, unless the wheel turns back.
  if (Math.sign(lines) !== Math.sign(pane.wheel)) pane.wheel = 0;
  pane.wheel += lines;
  const steps = Math.trunc(pane.wheel);
  pane.wheel -= steps;
  const [up, count] = [steps < 0, Math.abs(steps)];
  if (mouse) {
    const at = core._mouseCoordsService.getMouseReportCoords(event, core.screenElement);
    for (let step = 0; at && step < count; step += 1) {
      core._mouseService._triggerMouseEvent({ ...at, button: 4, action: up ? 0 : 1, ctrl: event.ctrlKey, alt: event.altKey, shift: false });
    }
  } else if (count) {
    term.input(`\x1b${term.modes.applicationCursorKeysMode ? "O" : "["}${up ? "A" : "B"}`.repeat(count));
  }
  return false;
}

/**
 * Sends what an input method types late. Under one, as when Chinese is typed,
 * xterm.js reads the text a key added once a timer fires: the character of a
 * key that composes nothing, such as a digit or +, and the words a composition
 * committed with the sign that ended them, such as ？. WebKit hands that text
 * over apart from the key, so it can land after the timer and before the key
 * is let go, when xterm.js does not take the input event's text either, and
 * the character was lost. A character typed with ⇧, which WebKit hands over
 * before its key, xterm.js sends itself since 6.1.
 */
export function catchLateText(term: Terminal) {
  const core = coreOf(term);
  const helper = core?._compositionHelper;
  if (!helper?._handleAnyTextareaChanges || !helper._finalizeComposition) return;
  const area = term.textarea!;
  let read: string | null = null; // What xterm.js has read of the text a key added, while that key is down.
  for (const name of ["_handleAnyTextareaChanges", "_finalizeComposition"] as const) {
    const own = helper[name];
    helper[name] = function (this: CompositionHelper, ...args: unknown[]) {
      own.apply(this, args);
      // Queued after xterm.js's own timer, so it sees what that one read.
      setTimeout(() => !this._isComposing && (read = area.value));
    };
  }
  area.addEventListener("keydown", () => (read = null), true);
  area.addEventListener("input", () => {
    const before = read;
    read = null;
    // Once the key is up, xterm.js sends the input event's text itself.
    if (before === null || helper._isComposing || !core._keyDownSeen) return;
    // Read as xterm.js reads a change: text added, a character deleted, or text replaced.
    const now = area.value;
    let typed = now.replace(before, "");
    if (now.length < before.length) typed = "\x7f";
    else if (now.length === before.length) typed = now === before ? "" : now;
    if (!typed) return;
    helper._dataAlreadySent = typed;
    core.coreService.triggerDataEvent(typed, true);
  });
}

// What a Mac terminal sends for keys that edit text as they do elsewhere on
// macOS, as Ghostty and Terminal do: ⌘← and ⌘→ go to the line's ends, ⌥← and
// ⌥→ a word along, ⌘⌫, ⌘⌦ and ⌥⌦ delete to the line's start, its end and the
// word's end. ⇧⏎ sends ^J, which a shell runs as Return and an agent takes as
// a line break in its prompt, as in iTerm2.
const MAC_KEYS: Record<string, string> = {
  "meta+ArrowLeft": "\x01",
  "meta+ArrowRight": "\x05",
  "meta+Backspace": "\x15",
  "meta+Delete": "\x0b",
  "alt+ArrowLeft": "\x1bb",
  "alt+ArrowRight": "\x1bf",
  "alt+Delete": "\x1bd",
  "shift+Enter": "\n",
};

// A program told of keys in full hears ⇧⏎ from xterm.js as itself. ⌥⏎ it
// would not: xterm.js keeps ⌥ on a Mac for the characters it composes.
const FULL_KEYS: Record<string, string | undefined> = { "shift+Enter": undefined, "alt+Enter": "\x1b[13;3u" };

/** Whether the pane's program asked to be told of keys in full. */
const fullKeys = (pane: TermPane) => Boolean(coreOf(pane.term).coreService.kittyKeyboard?.flags);

/** The keys that change what another means, in the order a key is written with them. */
const HELD = ["meta", "alt", "shift", "ctrl"] as const;

/** Types what a Mac terminal sends for `event`, if it is one of those keys. True when it was. */
export function macKey(pane: TermPane, event: KeyboardEvent) {
  if (event.type !== "keydown") return false;
  const held = HELD.filter((name) => event[`${name}Key`]);
  const key = held.length === 1 ? `${held[0]}+${event.key}` : "";
  const text = key in FULL_KEYS && fullKeys(pane) ? FULL_KEYS[key] : MAC_KEYS[key];
  if (text === undefined || (!mac && held[0] !== "shift")) return false;
  event.preventDefault();
  pane.term.input(text);
  return true;
}

/**
 * Whether a key is the Mac's own and not the program's: any with ⌘, as in
 * Terminal and iTerm2, where ⌘A selects all the pane holds. Told of keys in
 * full, a program would otherwise take ⌘C or ⌘Q, and the menu never hear it.
 */
export function menuKey(pane: TermPane, event: KeyboardEvent) {
  if (!mac || !event.metaKey) return false;
  if (event.type === "keydown" && [...HELD.filter((name) => event[`${name}Key`]), event.code].join("+") === "meta+KeyA") pane.term.selectAll();
  return true;
}

// What a pane calls itself when a program asks, with the version once the desktop app has said it.
export let terminalName = "NoemaDeck";
tauri?.app
  ?.getVersion()
  .then((version) => (terminalName = `NoemaDeck ${version}`))
  .catch(() => {});

/** The report that says whether Deck is dark (1) or light (2). */
export const scheme = () => `\x1b[?997;${look.mode === "dark" ? 1 : 2}n`;

/** Copies the pane's output to its terminal until the process ends or the pane closes. */
export async function follow(pane: TermPane) {
  const id = pane.id;
  while (panes.includes(pane)) {
    let reply: PaneReply;
    try {
      reply = await paneCall("read", { pane: id });
    } catch {
      return;
    }
    // Closing a pane ends its last read, which then has nothing to show, and
    // so does a tab that let its terminal's program go to run its chat's.
    if (!panes.includes(pane) || pane.id !== id) return;
    if (reply.data) {
      if (pane.host && pane.heard <= pane.born) checkHosts(); // Its first words: the connection is open.
      pane.heard = Date.now();
      if (!seen(pane) && pane.heard - pane.born > timing.settle) pane.unseen = true;
      // A busy machine can bring a program's new drawing after the hold let go.
      if (!pane.held && pane.heard - (pane.resized ?? 0) < REDRAW.late && reply.data.includes("\x1b[3J")) holdRedraw(pane, placeOf(pane.term));
      const data = asDrawn(pane, reply.data);
      if (pane.held) {
        pane.held.data += data;
        waitRedraw(pane, REDRAW.quiet);
      } else {
        pane.term.write(data);
      }
    }
    if (reply.exited) {
      if (pane.host) checkHosts();
      showRedraw(pane);
      // A process that ends at once most likely failed, and what it printed says why.
      if (Date.now() - pane.born > timing.linger) return closePane(pane);
      pane.ended = true;
      // The session is free for its chat to run.
      Object.assign(pane, { runs: undefined, asked: false });
      pane.chat?.set({ live: false, held: false });
      pane.term.write("\r\n\x1b[2mEnded.\x1b[0m\r\n");
      return arrange();
    }
  }
}
