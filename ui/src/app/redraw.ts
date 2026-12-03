// Keeping the reader's place as a terminal's size changes: what its program
// draws again is held off the screen until it is done, and the view goes back
// to where the reader was.

import type { IBuffer, Terminal } from "@xterm/xterm";
import { coreOf } from "../terminal/xterm";
import { panes, type Place, type TermPane } from "./state";

// Milliseconds a pane waits, after its size changes, for its program to start
// drawing again, for it to stop, and at most, before it shows what was drawn.
// A program that clears its scrollback later than `start`, but within `late`,
// is drawing again too.
export const REDRAW = { start: 250, quiet: 100, most: 800, late: 2000 };

/**
 * Fits a pane's terminal to its box, and keeps the reader on what they were
 * reading. At a new width xterm.js wraps the lines again, and that moves the
 * view: joined, the rows above the reader go, and it slides towards the foot.
 * So the reader is put back before the frame is shown. Then the program draws
 * again, an agent maybe everything it shows, which is kept off the screen
 * until it is done.
 */
export function fitPane(pane: TermPane) {
  const { term } = pane;
  // A terminal out of sight, behind its chat or another tab, has no box, and
  // xterm.js would fit it to two columns and one row, which its program would
  // then draw for. It keeps its size until it shows again.
  if (!pane.body.offsetWidth || !pane.body.offsetHeight) return;
  const size = pane.fit.proposeDimensions();
  if (!size || (size.cols === term.cols && size.rows === term.rows)) return;
  const place = pane.held ? pane.held.place : placeOf(term);
  pane.fit.fit();
  goBack(term, place);
  pane.resized = Date.now();
  if (pane.id !== null && !pane.ended) holdRedraw(pane, place);
  else place?.mark?.dispose();
}

/** Keeps what a pane's program draws off the screen until it pauses, or for long enough. */
export function holdRedraw(pane: TermPane, place: Place) {
  pane.held ??= { place, top: 0, data: "", timer: 0, until: Date.now() + REDRAW.most };
  pane.held.top = pane.term.buffer.active.viewportY;
  waitRedraw(pane, REDRAW.start);
}

/** Shows what a pane holds after `wait` milliseconds more without output, or once it has held it long enough. */
export function waitRedraw(pane: TermPane, wait: number) {
  const held = pane.held;
  if (!held) return;
  clearTimeout(held.timer);
  held.timer = window.setTimeout(() => showRedraw(pane), Math.min(wait, held.until - Date.now()));
}

/** Shows what a pane's program drew while held, all at once, and the reader where they were. */
export function showRedraw(pane: TermPane) {
  const held = pane.held;
  if (!held) return;
  clearTimeout(held.timer);
  pane.held = undefined;
  const done = () => held.place?.mark?.dispose();
  if (!panes.includes(pane)) return done(); // Closed, and its terminal let go.
  // A reader who scrolled meanwhile stays where they went.
  const stay = pane.term.buffer.active.viewportY === held.top;
  // xterm.js shows it as one frame, which the program's own frames would end early.
  const data = held.data.replaceAll("\x1b[?2026h", "").replaceAll("\x1b[?2026l", "");
  pane.term.write(`\x1b[?2026h${data}\x1b[?2026l`, () => {
    if (stay) goBack(pane.term, held.place);
    done();
  });
}

/** The text of a buffer row, with its runs of spaces made one. */
const rowText = (buffer: IBuffer, y: number) => buffer.getLine(y)?.translateToString(true).replace(/\s+/g, " ").trim() ?? "";

/** Where the reader is in a pane's scrollback, or null at its foot. The mark it holds is the caller's to dispose of. */
export function placeOf(term: Terminal): Place {
  const buffer = term.buffer.active;
  if (buffer.viewportY >= buffer.baseY) return null;
  let line = buffer.viewportY;
  while (line > 0 && buffer.getLine(line)?.isWrapped) line -= 1;
  const mark = term.registerMarker(line - buffer.baseY - buffer.cursorY);
  const place = { mark, into: buffer.viewportY - line, words: null, offset: 0, fromFoot: buffer.baseY - buffer.viewportY };
  for (let offset = 0; offset < term.rows; offset += 1) {
    const text = rowText(buffer, buffer.viewportY + offset);
    if (text.length >= 12) return { ...place, words: text.slice(0, 16), offset };
  }
  return place;
}

/**
 * Scrolls back to `place`, and draws it at once: to the line it marks,
 * however that is wrapped now. Once the scrollback was cleared and the mark
 * with it, to the row its words start on that is nearest where the view was,
 * or to as far from the foot when no row has them.
 */
function goBack(term: Terminal, place: Place) {
  const buffer = term.buffer.active;
  let line = buffer.baseY;
  if (place?.mark && !place.mark.isDisposed) {
    line = place.mark.line;
    for (let row = 0; row < place.into && buffer.getLine(line + 1)?.isWrapped; row += 1) line += 1;
  } else if (place) {
    const guess = buffer.baseY - place.fromFoot;
    const words = place.words;
    let best: number | null = null;
    for (let y = 0, next = rowText(buffer, 0); words && y < buffer.length; y += 1) {
      const row = next;
      next = rowText(buffer, y + 1);
      // The words may now run on to the next row.
      const here = row.includes(words) || (!next.includes(words) && `${row} ${next}`.includes(words));
      if (here && (best === null || Math.abs(y - place.offset - guess) < Math.abs(best - guess))) best = y - place.offset;
    }
    line = best ?? guess;
  }
  line = Math.max(0, Math.min(buffer.baseY, line));
  // The public scroll glides, and goes through the viewport, whose range xterm.js
  // leaves as it was until the next frame. The buffer's own scroll is at once.
  const core = coreOf(term);
  if (!core._bufferService) return term.scrollToLine(line);
  core._bufferService.scrollLines(line - buffer.viewportY);
  core._bufferService.isUserScrolling = line < buffer.baseY;
  // Without a scroll, as at the foot, xterm.js leaves the scrollbar where the
  // view was before the lines were wrapped again, and the wheel would leap.
  core._viewport?._sync();
  // xterm.js drew the moved view as it changed size, and the page is painted
  // before its next frame: drawn now, the reader never sees it.
  core._renderService?.refreshRows(0, term.rows - 1, true);
}
