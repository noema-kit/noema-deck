// Deck's keyboard shortcuts and the keys they are on. Each has its own key,
// and the person can move it to another in Settings; the core keeps the ones
// moved. A key is written as the modifiers held, in the order `ctrl`, `alt`,
// `shift`, `mod`, then the key's code: `shift+mod+KeyD`, where `mod` is
// Command on macOS and Control elsewhere.

import type { Shortcuts } from "./types";

export const mac = navigator.platform.startsWith("Mac") || navigator.userAgent.includes("Mac");

/** Something a key does. One with `inPane` acts on panes, and takes its key only in one. */
export interface Action {
  id: string;
  label: string;
  group: string;
  key: string;
  inPane?: boolean;
}

/** Every shortcut, in the order Settings lists them, with its own key. */
export const ACTIONS: Action[] = [
  { id: "map", label: "Map", group: "Window", key: "ctrl+mod+Digit1" },
  { id: "shell", label: "Terminal", group: "Window", key: "ctrl+mod+Digit2" },
  { id: "monitor", label: "Monitor", group: "Window", key: "ctrl+mod+Digit3" },
  { id: "list", label: "Session list", group: "Window", key: "mod+KeyH" },
  { id: "search", label: "Search sessions", group: "Window", key: "mod+KeyF" },
  { id: "settings", label: "Settings", group: "Window", key: "mod+Comma" },
  { id: "shortcuts", label: "Keyboard shortcuts", group: "Window", key: "mod+Slash" },
  // As in VS Code.
  { id: "commands", label: "Command center", group: "Window", key: "shift+mod+KeyP" },
  { id: "go_to_tab", label: "Go to a tab", group: "Tabs", key: "mod+KeyP" },
  { id: "zoom_in", label: "Zoom in", group: "Window", key: "mod+Equal" },
  { id: "zoom_out", label: "Zoom out", group: "Window", key: "mod+Minus" },
  { id: "zoom_reset", label: "Actual size", group: "Window", key: "mod+Digit0" },
  { id: "new_session", label: "New session", group: "Sessions", key: "mod+KeyN" },
  { id: "needs_you", label: "Next session that needs you", group: "Sessions", key: "alt+mod+KeyA" },
  { id: "face", label: "Chat or terminal", group: "Sessions", key: "shift+mod+KeyJ" },
  { id: "new_shell", label: "New shell", group: "Terminal", key: "mod+KeyT" },
  { id: "connect", label: "Connect to a host", group: "Terminal", key: "shift+mod+KeyK" },
  { id: "close_pane", label: "Close tab", group: "Terminal", key: "mod+KeyW" },
  { id: "background", label: "Run in background", group: "Terminal", key: "alt+mod+KeyW" },
  // Their names in the store are older than tabs.
  { id: "next_open", label: "Next tab", group: "Tabs", key: "shift+mod+BracketRight" },
  { id: "previous_open", label: "Previous tab", group: "Tabs", key: "shift+mod+BracketLeft" },
  // As in browsers and iTerm2: Control-Tab, which a terminal has no use for, on macOS too.
  { id: "next_tab", label: "Cycle tabs", group: "Tabs", key: mac ? "ctrl+Tab" : "mod+Tab" },
  { id: "previous_tab", label: "Cycle tabs back", group: "Tabs", key: mac ? "ctrl+shift+Tab" : "shift+mod+Tab" },
  // ⌘1 to ⌘8 bring that tab of the group in front, and ⌘9 its last.
  ...[1, 2, 3, 4, 5, 6, 7, 8].map((n) => ({ id: `tab_${n}`, label: `Tab ${n}`, group: "Tabs", key: `mod+Digit${n}` })),
  { id: "tab_last", label: "Last tab", group: "Tabs", key: "mod+Digit9" },
  // As in Terminal and iTerm2.
  { id: "clear", label: "Clear the pane", group: "Terminal", key: "mod+KeyK", inPane: true },
  { id: "find", label: "Find in the pane", group: "Terminal", key: "shift+mod+KeyF" },
  { id: "reopen_pane", label: "Reopen closed tab", group: "Terminal", key: "shift+mod+KeyT" },
  // As in Vim: a vertical split puts the panes side by side.
  { id: "split_right", label: "Split the pane right", group: "Terminal", key: mac ? "ctrl+mod+KeyV" : "mod+KeyD" },
  { id: "split_down", label: "Split the pane down", group: "Terminal", key: mac ? "ctrl+mod+KeyH" : "shift+mod+KeyD" },
  { id: "next_pane", label: "Next pane", group: "Terminal", key: "mod+BracketRight" },
  { id: "previous_pane", label: "Previous pane", group: "Terminal", key: "mod+BracketLeft" },
  { id: "pane_left", label: "Pane on the left", group: "Terminal", key: "alt+mod+ArrowLeft" },
  { id: "pane_right", label: "Pane on the right", group: "Terminal", key: "alt+mod+ArrowRight" },
  { id: "pane_up", label: "Pane above", group: "Terminal", key: "alt+mod+ArrowUp" },
  { id: "pane_down", label: "Pane below", group: "Terminal", key: "alt+mod+ArrowDown" },
  { id: "files", label: "Files", group: "Files", key: "shift+mod+KeyE" },
  { id: "changes", label: "Changes", group: "Files", key: "shift+mod+KeyG" },
  { id: "side", label: "Side panel", group: "Files", key: "alt+mod+KeyB" },
  { id: "go_to_file", label: "Go to a file", group: "Files", key: "alt+mod+KeyP" },
  { id: "save", label: "Save the file", group: "Files", key: "mod+KeyS" },
  { id: "fit", label: "Show every domain", group: "Map", key: "shift+mod+Digit0" },
];

let moved: Shortcuts = {}; // The keys the person chose, by action.

/** The key an action is on now. */
export const keyOf = (id: string) => moved[id] ?? ACTIONS.find((action) => action.id === id)!.key;

/** Takes the shortcuts the core keeps. */
export function setMoved(shortcuts: Shortcuts) {
  moved = { ...shortcuts };
  label();
}

const NAMES: Record<string, string> = {
  Comma: ",", Period: ".", Slash: "/", Semicolon: ";", Quote: "'", Backquote: "`",
  BracketLeft: "[", BracketRight: "]", Backslash: "\\", Minus: "-", Equal: "=",
  Enter: "↩", Space: "Space", Tab: "⇥", Backspace: "⌫", Escape: "⎋",
  ArrowLeft: "←", ArrowRight: "→", ArrowUp: "↑", ArrowDown: "↓",
};

/** A key as the keys printed on a keyboard, such as ⇧⌘D, or Ctrl+Shift+D elsewhere than macOS. */
export function display(key: string) {
  const parts = key.split("+");
  const code = parts.pop()!;
  const name = NAMES[code] ?? code.replace(/^(Key|Digit|Numpad)/, "");
  const signs: Record<string, string> = mac
    ? { ctrl: "⌃", alt: "⌥", shift: "⇧", mod: "⌘" }
    : { mod: "Ctrl+", ctrl: "Ctrl+", alt: "Alt+", shift: "Shift+" };
  const order = ["ctrl", "alt", "shift", "mod"].filter((part) => parts.includes(part));
  return order.map((part) => signs[part]).join("") + name;
}

/**
 * The key a press makes, or null without Command (Control elsewhere than
 * macOS), which every shortcut but Control-Tab is held with, so Control keys
 * reach the terminal. Elsewhere than macOS, Control with a letter or a
 * bracket belongs to the terminal (Control-[ is Escape), so such a shortcut
 * takes Shift as well, and that Shift is not part of the key.
 */
export function pressed(event: KeyboardEvent) {
  if (["Meta", "Control", "Alt", "Shift"].includes(event.key)) return null;
  const control = event.code.startsWith("Key") || /^(BracketLeft|BracketRight|Backslash)$/.test(event.code);
  let shift = event.shiftKey;
  if (!mac && event.ctrlKey && control) {
    if (!event.shiftKey) return null;
    shift = false;
  }
  const held = mac ? event.metaKey : event.ctrlKey;
  // Control-Tab is the one key held without Command, as no terminal program takes it.
  if (mac && !held && event.ctrlKey && event.code === "Tab") return `ctrl+${event.altKey ? "alt+" : ""}${event.shiftKey ? "shift+" : ""}Tab`;
  if (!held) return null;
  const parts = [];
  if (mac && event.ctrlKey) parts.push("ctrl");
  if (event.altKey) parts.push("alt");
  if (shift) parts.push("shift");
  return [...parts, "mod", event.code].join("+");
}

/** The action a key press runs, if any: in a pane, one that acts on panes comes first. */
export function actionFor(event: KeyboardEvent, inPane = false) {
  const key = pressed(event);
  if (!key) return null;
  const on = ACTIONS.filter((action) => keyOf(action.id) === key && (inPane || !action.inPane));
  return (on.find((action) => action.inPane) ?? on[0])?.id ?? null;
}

/** Puts each shortcut's key in the titles and placeholders that mention it. */
export function label() {
  for (const node of document.querySelectorAll<HTMLElement & { placeholder?: string }>("[data-action]")) {
    const key = display(keyOf(node.dataset.action!));
    const base = node.dataset.label ?? (node.dataset.label = node.getAttribute(node.placeholder !== undefined ? "placeholder" : "title")!);
    node.setAttribute(node.placeholder !== undefined ? "placeholder" : "title", `${base} (${key})`);
  }
}
