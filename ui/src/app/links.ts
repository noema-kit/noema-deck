// Paths in and out of a pane: links in its text that no program marked,
// followed with ⌘-click, and files dropped on it, given to it by their paths.

import type { IBuffer, ILink } from "@xterm/xterm";
import { mac } from "../shared/keys";
import { openTarget } from "../side/side";
import { coreOf } from "../terminal/xterm";
import { activate } from "./panes";
import { paneCall, tauri } from "./requests";
import { panes, state, type TermPane } from "./state";
import { complain } from "./toast";

// Links in a pane's text that no program marked: web addresses, and paths,
// from the root, the home folder or here, with a slash, or a file's name with
// its kind, then maybe a line and a column. A path is a link only where the
// core finds a file or a folder.
const WEB_LINK = /\b(?:https?:\/\/|mailto:)[^\s<>"'`]+/g;
const PATH_LINK = /(?:~|\.{1,2})?\/[^\s<>"'`()[\]{}|]+|[\w@+-][\w.@+-]*\/[^\s<>"'`()[\]{}|]*|[\w@+-][\w.@+-]*\.[A-Za-z]\w{0,7}(?::\d+){0,2}/g;
const KEPT = 5000; // Milliseconds a pane remembers whether a path names something.

/** The links in the text around buffer row `row`, counted from 1, as xterm.js asks for them. */
export async function textLinks(pane: TermPane, row: number): Promise<ILink[]> {
  const { text, cells } = lineAround(pane.term.buffer.active, row - 1);
  const trim = (match: RegExpExecArray) => {
    const found = match[0].replace(/[.,;:!?'")\]}>]+$/, "");
    return { text: found, start: match.index, end: match.index + found.length };
  };
  const web = [...text.matchAll(WEB_LINK)].map(trim);
  const paths = pane.host ? [] : [...text.matchAll(PATH_LINK)].map(trim).filter((path) => path.text && !web.some((link) => path.start < link.end && link.start < path.end));
  const named = paths.length ? await located(pane, paths.map((path) => path.text)) : () => null;
  return [...web, ...paths.filter((path) => named(path.text))]
    .map(({ text, start, end }) => {
      const [first, last] = [cells[start], cells[end - 1]];
      const range = { start: { x: first.x, y: first.y }, end: { x: last.x + last.width - 1, y: last.y } };
      return { text, range, activate() {}, decorations: { underline: true, pointerCursor: true } };
    })
    .filter(({ range }) => range.start.y <= row && row <= range.end.y);
}

/**
 * The text of the line holding buffer row `row`, counted from 0, with the rows
 * it wraps onto, and the cell each of its characters sits in, counted from 1.
 * A wide character, as Chinese ones are, takes two cells.
 */
function lineAround(buffer: IBuffer, row: number) {
  let [first, last] = [row, row];
  while (first > 0 && buffer.getLine(first)?.isWrapped) first -= 1;
  while (buffer.getLine(last + 1)?.isWrapped) last += 1;
  let text = "";
  const cells: { x: number; y: number; width: number }[] = [];
  for (let y = first; y <= last; y += 1) {
    const line = buffer.getLine(y);
    for (let x = 0; line && x < line.length; x += 1) {
      const cell = line.getCell(x);
      if (!cell?.getWidth()) continue;
      const chars = cell.getChars() || " ";
      text += chars;
      for (let unit = 0; unit < chars.length; unit += 1) cells.push({ x: x + 1, y: y + 1, width: cell.getWidth() });
    }
  }
  return { text, cells };
}

/** Asks the core which of `texts` name a file or a folder, and answers by text. */
async function located(pane: TermPane, texts: string[]) {
  const now = Date.now();
  const known = (pane.located ??= new Map());
  if (known.size > 1000) known.clear();
  const asked = [...new Set(texts)].filter((text) => !(now - (known.get(text)?.at ?? 0) < KEPT));
  if (asked.length && pane.id !== null) {
    const { paths } = await paneCall("locate", { pane: pane.id, paths: asked });
    asked.forEach((text, at) => known.set(text, { path: paths![at], at: now }));
  }
  return (text: string) => known.get(text)?.path;
}

/**
 * Opens the link under the pointer on ⌘-click, Control-click elsewhere than
 * macOS, before xterm.js passes the click to a program that asked for the mouse.
 */
export function followLink(pane: TermPane, event: MouseEvent) {
  if (!(mac ? event.metaKey : event.ctrlKey) || event.button !== 0 || pane.id === null) return;
  const core = coreOf(pane.term);
  const link = core.linkifier?.currentLink?.link;
  const at = core._mouseCoordsService?.getCoords(event, core.screenElement, pane.term.cols, pane.term.rows);
  if (!link || !at) return;
  // Measured as xterm.js measures whether the pointer is on a link.
  const place = ({ x, y }: { x: number; y: number }) => y * pane.term.cols + x;
  const pointer = place({ x: at[0], y: at[1] + pane.term.buffer.active.viewportY });
  if (pointer < place(link.range.start) || pointer > place(link.range.end)) return;
  event.preventDefault();
  event.stopPropagation();
  // A file opens in the side panel, at the line a link names; a web address,
  // an app, or anything with ⌥ held, opens as the Finder would.
  const file = !event.altKey && fileOf(pane, link.text);
  if (file) openTarget(file.path, file.line, file.column);
  else paneCall("follow", { pane: pane.id, link: link.text }).catch(complain);
}

/**
 * The file or folder a link in `pane` names, with the line and column it
 * gives, as `src/main.rs:12:5`, or `file:///…#L12`. A web address or an app
 * names none.
 */
function fileOf(pane: TermPane, text: string) {
  if (pane.host) return null; // Its files are not on this machine.
  const address = text.startsWith("file://");
  const path = address ? decodeURIComponent(text.replace(/^file:\/\/[^/]*/, "").split(/[?#]/)[0]) : pane.located?.get(text)?.path;
  if (!path || /\.app\/?$/.test(path)) return null;
  const [, line, column] = (address ? text.match(/#L(\d+)(?:C(\d+))?/) : text.match(/:(\d+)(?::(\d+))?$/)) ?? [];
  return { path, line: line ? Number(line) : null, column: column ? Number(column) : null };
}

const SPECIAL = /[\s!"#$&'()*;<=>?[\\\]^`{|}~]/g; // What a shell reads as more than itself.

/** Gives the files dropped at `x`, `y` to the pane there, by their paths. True when a pane took them. */
export function dropFiles(paths: string[], x: number, y: number) {
  const pane = panes.find((item) => (item.id !== null || (item as TermPane).reads) && item.node.contains(document.elementFromPoint(x, y)));
  if (!pane || !paths.length) return false;
  activate(pane);
  pane.face.drop(paths);
  return true;
}

/**
 * Pastes paths into a pane's terminal, as Terminal does with dropped files: a
 * shell's special characters escaped, and a space after them. A paste of a
 * picture's path is how Claude Code takes a dropped picture.
 */
export function pastePaths(pane: TermPane, paths: string[]) {
  pane.term.focus();
  pane.term.paste(`${paths.map((path) => path.replace(SPECIAL, "\\$&")).join(" ")} `);
}

// The window takes files dropped on it from Finder, and says where in its
// points, which the page's zoom scales: not in the screen's pixels, as Tauri
// names them, so a Retina screen does not halve them.
tauri?.webview.getCurrentWebview().onDragDropEvent(({ payload }) => {
  if (payload.type === "drop") dropFiles(payload.paths, payload.position.x / state.zoom, payload.position.y / state.zoom);
});
