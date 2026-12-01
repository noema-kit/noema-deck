// A program that drew for a light ground and is now shown on a dark one, or
// the other way round. Deck cannot ask such a program for other colours, so it
// turns over the ones the program chose: each keeps its hue and its strength
// and takes the lightness opposite its own, so black becomes white and a pale
// tint a deep one. Turning twice gives a colour back exactly, so a pane can go
// to the other mode and return with nothing lost.

import type { ITheme, Terminal } from "@xterm/xterm";
import { coreOf } from "./xterm";

/** A colour, as 0xRRGGBB, turned over: every channel moves by the same step, which keeps the hue and swaps how far the colour is from black and from white. */
function turned(colour: number) {
  const red = (colour >> 16) & 255;
  const green = (colour >> 8) & 255;
  const blue = colour & 255;
  const step = 255 - Math.max(red, green, blue) - Math.min(red, green, blue);
  return ((red + step) << 16) | ((green + step) << 8) | (blue + step);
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
  const solid = SIXTEEN.filter((name) => /^#[0-9a-f]{6}$/i.test(theme[name] ?? ""));
  return Object.fromEntries(solid.map((name) => [name, hex(turned(parseInt(theme[name]!.slice(1), 16)))]));
}

const SGR = /\x1b\[([\d;:]*)m/g;
const CUT = /\x1b(?:\[[\d;:]*)?$/; // The start of a sequence whose end is still to come.

/**
 * What a program wrote, with the colours it named in full turned over. A
 * colour of the theme's sixteen is left as written: the pane's palette turns
 * those. `rest` is the start of a sequence cut short at the end, to put before
 * what the program writes next.
 */
export function turnText(text: string) {
  const rest = CUT.exec(text)?.[0] ?? "";
  // Most sequences set no colour in full, and pass as they are.
  const turn = (whole: string, params: string) => (/(?:^|;)[345]8[;:]/.test(params) ? `\x1b[${turnedParams(params)}m` : whole);
  return { text: text.slice(0, text.length - rest.length).replace(SGR, turn), rest };
}

/** The parameters of a sequence that sets colours, with those given as red, green and blue or as one of 256 turned over. */
function turnedParams(params: string) {
  const parts = params.split(";");
  const out: string[] = [];
  const rgb = (channels: string[]) => channels.reduce((colour, channel) => (colour << 8) | (Number(channel) & 255), 0);
  const apart = (colour: number) => [colour >> 16, (colour >> 8) & 255, colour & 255].map(String);
  for (let at = 0; at < parts.length; at += 1) {
    const fields = parts[at].split(":");
    const colours = ["38", "48", "58"].includes(fields[0]); // Text, ground and underline.
    if (colours && fields.length > 1) {
      // In one parameter, its fields apart by colons: 38:2::R:G:B, 38:2:R:G:B or 38:5:N.
      const colour = fields[1] === "2" && fields.length >= 5 ? rgb(fields.slice(-3)) : fields[1] === "5" ? listed(Number(fields[2])) : null;
      out.push(colour === null ? parts[at] : `${fields[0]}:2::${apart(turned(colour)).join(":")}`);
    } else if (colours && parts[at + 1] === "2" && at + 4 < parts.length) {
      out.push(parts[at], "2", ...apart(turned(rgb(parts.slice(at + 2, at + 5)))));
      at += 4;
    } else if (colours && parts[at + 1] === "5" && at + 2 < parts.length) {
      const colour = listed(Number(parts[at + 2]));
      out.push(parts[at], ...(colour === null ? ["5", parts[at + 2]] : ["2", ...apart(turned(colour))]));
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

/** A cell's colour, turned over when the program named it in full. */
function turnedCell(colour: number) {
  const kind = colour & KIND;
  const plain = kind === FULL ? colour & 0xffffff : kind === LISTED ? listed(colour & 255) : null;
  return plain === null ? colour : (colour & ~0x3ffffff) | FULL | turned(plain);
}

/** Turns over the colours of everything a terminal holds: both screens with their scrollback, and the colours its next text takes. */
export function turnCells(term: Terminal) {
  const core = coreOf(term);
  const buffers = core._bufferService?.buffers;
  if (!buffers) return;
  const turn = (held?: { fg: number; bg: number }) => held && Object.assign(held, { fg: turnedCell(held.fg), bg: turnedCell(held.bg) });
  for (const buffer of [buffers.normal, buffers.alt]) {
    for (let row = 0; row < buffer.lines.length; row += 1) {
      const cells = buffer.lines.get(row)?._data;
      // A cell is three numbers: its character, then the colours of its text and of its ground.
      for (let at = 0; cells && at + 2 < cells.length; at += 3) {
        cells[at + 1] = turnedCell(cells[at + 1]);
        cells[at + 2] = turnedCell(cells[at + 2]);
      }
    }
    turn(buffer.savedCurAttrData);
  }
  turn(core._inputHandler?._curAttrData);
  term.refresh(0, term.rows - 1);
}
