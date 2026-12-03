// The colours a program names in full, redrawn for the page. A program that
// drew for a light ground and is now shown on a dark one, or the other way
// round, has them turned over: Deck cannot ask such a program for other
// colours, so each keeps its hue and its strength and takes the lightness
// opposite its own, so black becomes white and a pale tint a deep one. Text
// turns over exactly, so it keeps its contrast; a ground turns more gently,
// so the plate a program puts behind code stays as faint on a light page as
// it was on a dark one, as the chat draws code. Turning twice gives text back
// exactly and a ground within a step or two, so a pane can go to the other
// mode and return with nothing seen lost. A theme can also soften them in a
// mode, to its own quieter tone, and gives them back when it leaves.

import type { ITheme, Terminal } from "@xterm/xterm";
import { coreOf } from "./xterm";

/** How far a ground's lightness bends as it turns: on the curve x^G + y^G = 1, its own inverse, as 1 is for text. */
const GROUND = 1.4;

/** A colour written in full, as `#rrggbb`. */
export const HEX = /^#[0-9a-f]{6}$/i;

/** A colour written as `#rrggbb`, apart into red, green and blue. */
export const channels = (hex: string) => [1, 3, 5].map((at) => parseInt(hex.slice(at, at + 2), 16));

/** A colour, as 0xRRGGBB, apart into red, green and blue. */
const apart = (colour: number) => [colour >> 16, (colour >> 8) & 255, colour & 255];

/** Halfway between a colour's strongest channel and its weakest. */
const lightness = (channels: number[]) => (Math.max(...channels) + Math.min(...channels)) / 2;

/**
 * A colour, as 0xRRGGBB, turned over: every channel moves by the same step,
 * which keeps the hue. Text swaps how far it is from black and from white; a
 * `ground` takes the lightness its own has on the gentler curve, so a dark
 * plate turns to a faint one, not a grey one.
 */
export function turned(colour: number, ground = false) {
  const channels = apart(colour);
  const [most, least] = [Math.max(...channels), Math.min(...channels)];
  const light = lightness(channels);
  const to = ground ? 255 * (1 - (light / 255) ** GROUND) ** (1 / GROUND) : 255 - light;
  // A strong colour moves only as far as its channels allow.
  const step = Math.max(-least, Math.min(255 - most, Math.round(to - light)));
  return channels.reduce((out, channel) => (out << 8) | (channel + step), 0);
}

/**
 * How a theme softens, in one mode, the colours a program names in full: the
 * share of its strength each keeps, and the lightness of the terminal's
 * ground, which each draws nearer.
 */
export interface Tone {
  keep: number;
  ground: number;
}

/** How a colour draws toward the terminal's ground: its distance from it, as a share of the way to black, is raised to this power, so a pale plate comes much nearer and dark text hardly moves. */
const NEAR = 1.25;

/** A theme's tone for a mode, from the share it keeps and the terminal's ground. None where colours keep all their strength. */
export function toneFor(keep: number | undefined, ground: string | undefined): Tone | null {
  if (keep === undefined || keep >= 1 || !HEX.test(ground ?? "")) return null;
  return { keep, ground: lightness(channels(ground!)) };
}

/**
 * A colour softened by a tone, or, `back`, given its own again. It keeps its
 * hue and comes nearer a grey; and darker than the terminal's ground, it
 * comes nearer that too, the paler the nearer, so the plate behind code is as
 * faint as the chat's. Text and ground take the same, so a Powerline prompt's
 * arrows, drawn as text in the colour of the plate they end, still match it.
 */
export function toned(colour: number, tone: Tone, back = false) {
  const channels = apart(colour);
  const light = lightness(channels);
  const far = (tone.ground - light) / tone.ground;
  const to = far > 0 ? tone.ground * (1 - far ** (back ? 1 / NEAR : NEAR)) : light;
  const keep = back ? 1 / tone.keep : tone.keep;
  return channels.reduce((out, channel) => (out << 8) | Math.max(0, Math.min(255, Math.round(to + (channel - light) * keep))), 0);
}

/** The colour xterm.js draws for one of the 240 a theme leaves alone: a cube of six shades to a channel, then 24 greys. Null for one of the theme's sixteen. */
function listed(index: number) {
  if (!(index >= 16 && index <= 255)) return null;
  if (index >= 232) return 0x010101 * (8 + 10 * (index - 232));
  const shade = (step: number) => (step ? 55 + 40 * step : 0);
  return (shade(Math.floor((index - 16) / 36)) << 16) | (shade(Math.floor((index - 16) / 6) % 6) << 8) | shade((index - 16) % 6);
}

const NAMES = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white"] as const;
const SIXTEEN = [...NAMES, ...NAMES.map((name) => `bright${name[0].toUpperCase()}${name.slice(1)}` as `bright${Capitalize<typeof name>}`)];

/** A terminal theme's sixteen colours, turned over. */
export function turnedPalette(theme: ITheme): ITheme {
  const hex = (colour: number) => `#${colour.toString(16).padStart(6, "0")}`;
  const solid = SIXTEEN.filter((name) => HEX.test(theme[name] ?? ""));
  return Object.fromEntries(solid.map((name) => [name, hex(turned(parseInt(theme[name]!.slice(1), 16)))]));
}

const SGR = /\x1b\[([\d;:]*)m/g;
const CUT = /\x1b(?:\[[\d;:]*)?$/; // The start of a sequence whose end is still to come.

/** What a colour a program names in full, as 0xRRGGBB, becomes, as text or as a `ground`. */
export type Recolour = (colour: number, ground: boolean) => number;

/**
 * What a program wrote, with the colours it named in full redrawn. A colour of
 * the theme's sixteen is left as written: the pane's palette draws those.
 * `rest` is the start of a sequence cut short at the end, to put before what
 * the program writes next.
 */
export function recolourText(text: string, recolour: Recolour) {
  const rest = CUT.exec(text)?.[0] ?? "";
  // Most sequences set no colour in full, and pass as they are.
  const redraw = (whole: string, params: string) => (/(?:^|;)[345]8[;:]/.test(params) ? `\x1b[${recolouredParams(params, recolour)}m` : whole);
  return { text: text.slice(0, text.length - rest.length).replace(SGR, redraw), rest };
}

/** The parameters of a sequence that sets colours, with those given as red, green and blue or as one of 256 redrawn. */
function recolouredParams(params: string, recolour: Recolour) {
  const parts = params.split(";");
  const out: string[] = [];
  const rgb = (channels: string[]) => channels.reduce((colour, channel) => (colour << 8) | (Number(channel) & 255), 0);
  const written = (colour: number) => apart(colour).map(String);
  for (let at = 0; at < parts.length; at += 1) {
    const fields = parts[at].split(":");
    const colours = ["38", "48", "58"].includes(fields[0]); // Text, ground and underline.
    const ground = fields[0] === "48";
    if (colours && fields.length > 1) {
      // In one parameter, its fields apart by colons: 38:2::R:G:B, 38:2:R:G:B or 38:5:N.
      const colour = fields[1] === "2" && fields.length >= 5 ? rgb(fields.slice(-3)) : fields[1] === "5" ? listed(Number(fields[2])) : null;
      out.push(colour === null ? parts[at] : `${fields[0]}:2::${written(recolour(colour, ground)).join(":")}`);
    } else if (colours && parts[at + 1] === "2" && at + 4 < parts.length) {
      out.push(parts[at], "2", ...written(recolour(rgb(parts.slice(at + 2, at + 5)), ground)));
      at += 4;
    } else if (colours && parts[at + 1] === "5" && at + 2 < parts.length) {
      const colour = listed(Number(parts[at + 2]));
      out.push(parts[at], ...(colour === null ? ["5", parts[at + 2]] : ["2", ...written(recolour(colour, ground))]));
      at += 2;
    } else {
      out.push(parts[at]);
    }
  }
  return out.join(";");
}

// How xterm.js keeps a colour in a cell: two bits say what kind it is, and
// the low bits hold one of 256 or red, green and blue.
const KIND = 0x3000000;
const LISTED = 0x2000000;
const FULL = 0x3000000;

/** A cell's colour, of its text or its `ground`, redrawn when the program named it in full. */
function recolouredCell(colour: number, ground: boolean, recolour: Recolour) {
  const kind = colour & KIND;
  const plain = kind === FULL ? colour & 0xffffff : kind === LISTED ? listed(colour & 255) : null;
  return plain === null ? colour : (colour & ~0x3ffffff) | FULL | recolour(plain, ground);
}

/** Redraws the colours named in full of everything a terminal holds: both screens with their scrollback, and the colours its next text takes. */
export function recolourCells(term: Terminal, recolour: Recolour) {
  const core = coreOf(term);
  const buffers = core._bufferService?.buffers;
  if (!buffers) return;
  const cell = (colour: number, ground: boolean) => recolouredCell(colour, ground, recolour);
  const turn = (held?: { fg: number; bg: number }) => held && Object.assign(held, { fg: cell(held.fg, false), bg: cell(held.bg, true) });
  for (const buffer of [buffers.normal, buffers.alt]) {
    for (let row = 0; row < buffer.lines.length; row += 1) {
      const cells = buffer.lines.get(row)?._data;
      // A cell is three numbers: its character, then the colours of its text and of its ground.
      for (let at = 0; cells && at + 2 < cells.length; at += 3) {
        cells[at + 1] = cell(cells[at + 1], false);
        cells[at + 2] = cell(cells[at + 2], true);
      }
    }
    turn(buffer.savedCurAttrData);
  }
  turn(core._inputHandler?._curAttrData);
  term.refresh(0, term.rows - 1);
}
