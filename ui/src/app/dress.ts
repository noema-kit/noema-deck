// How a pane's terminal is drawn for the look: an agent that keeps the other
// mode's colours has them turned over, and a theme's tone softens the colours
// a program names in full.

import { look, themes } from "../settings/theme";
import type { Agent } from "../shared/types";
import { type Recolour, recolourCells, recolourText, type Tone, toned, turned, turnedPalette } from "../terminal/turn";
import { fitPane } from "./redraw";
import { keyOf, type Pane, sessionByKey, state, type TermPane } from "./state";
import { scheme, type } from "./terminal";

/** Agents that take a light or dark theme when they start, and keep it. */
const THEMED = new Set<Agent | undefined>(["claude", "antigravity"]);

/** Whether a pane's agent draws in the colours of the mode it started in, which Deck has since left. */
export const foreign = (pane: TermPane) => THEMED.has(pane.agent) && pane.light !== undefined && pane.light !== (look.mode === "light") && !pane.hears;

/**
 * Whether such a pane can start again on its session, to take its agent's own
 * colours for the mode. A session its agent has not stored yet could not be
 * found again.
 */
export const reopens = (pane: Pane) =>
  (pane as TermPane).runs === "terminal" && pane.face.foreign() && !pane.ended && Boolean(sessionByKey(pane.key)) && !state.snapshot.waiting.some((session) => keyOf(session) === pane.key);

/**
 * How a pane's terminal is drawn. An agent that draws for the other mode
 * would write dark text on what is now a dark ground, or pale plates on it.
 * So its pane shows that mode's sixteen colours turned over, as the colours
 * the agent names in full are, and text still too faint is shifted until it
 * reads. A theme with one mode borrows the other's sixteen from the first theme.
 */
export function dressOf(pane: TermPane) {
  // A shell shows the colours its person chose, a prompt's among them, as they are.
  if (!pane.agent) return { ...look.terminal, minimumContrastRatio: 1 };
  if (!foreign(pane)) return look.terminal;
  const mode = pane.light ? "light" : "dark";
  const own = look.theme?.terminal[mode] ?? [...themes.values()][0].terminal[mode] ?? {};
  return { ...look.terminal, theme: { ...look.terminal?.theme, ...turnedPalette(own) }, minimumContrastRatio: 4.5 };
}

/** Takes a new look on in a pane's terminal, and tells a program that asked when the page turned light or dark. */
export function restyle(pane: TermPane, turned: boolean) {
  dress(pane);
  // The graphics card keeps each glyph drawn in its colours, which a new
  // palette or contrast leaves stale until they are drawn again.
  pane.term.clearTextureAtlas();
  fitPane(pane);
  if (pane.hears && turned && pane.id !== null && !pane.ended) type(pane, scheme());
}

/**
 * How the look softens the colours a pane's program names in full: an
 * agent's own theme takes the theme's tone; a shell keeps what its person
 * chose, as a prompt's colours, as they are.
 */
export const toneOf = (pane: TermPane) => (pane.agent ? (look.tone ?? undefined) : undefined);

/**
 * Dresses a pane's terminal for the look. An agent that keeps the other
 * mode's colours goes on working: what it has drawn is turned over, and
 * turned back once the look is its own again. What any program has drawn
 * takes the look's tone, given its own colours back first.
 */
function dress(pane: TermPane) {
  Object.assign(pane.term.options, dressOf(pane));
  const over = foreign(pane);
  const [was, tone] = [pane.tone, toneOf(pane)];
  const turn = over !== Boolean(pane.turned);
  if (!turn && was?.keep === tone?.keep && was?.ground === tone?.ground) return;
  Object.assign(pane, { turned: over, tone });
  const onward = painting(turn, tone);
  recolourCells(pane.term, (colour, ground) => {
    const own = was ? toned(colour, was, true) : colour;
    return onward ? onward(own, ground) : own;
  });
}

/** What becomes of colours a program names in full: turned over, softened, both or neither. */
function painting(over: boolean, tone?: Tone): Recolour | null {
  if (!over && !tone) return null;
  return (colour, ground) => {
    const shown = over ? turned(colour, ground) : colour;
    return tone ? toned(shown, tone) : shown;
  };
}

/** What reaches a pane's terminal of what its program wrote: as written, or with its colours redrawn. */
export function asDrawn(pane: TermPane, data: string) {
  const whole = (pane.cut ?? "") + data;
  const recolour = painting(Boolean(pane.turned), pane.tone);
  const { text, rest } = recolour ? recolourText(whole, recolour) : { text: whole, rest: "" };
  pane.cut = rest;
  return text;
}
