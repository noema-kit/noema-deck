// Themes, and the person's choice of theme, mode and typefaces. A theme is a
// folder under `themes/` with a manifest, a style sheet of tokens and a map
// painter (see `docs/themes.md`). The build takes in every folder there: the
// manifests and painters with this file, the sheets beside the page. The core
// keeps the choice; this file puts it on the page and tells whoever watches,
// such as the map and the terminals.

import type { ITheme } from "@xterm/xterm";
import { $, keep } from "../shared/dom";
import type { Painter } from "../map/map";
import { HEX, type Tone, toneFor } from "../terminal/turn";
import type { Appearance, Mode } from "../shared/types";

type Shade = "light" | "dark";

/** A theme's manifest, `theme.json`. A theme with one mode leaves the other's colours out. */
interface Manifest {
  name: string;
  description: string;
  modes: Shade[];
  swatch: Record<Shade, string[]>;
  terminal: Record<Shade, ITheme>;
  /** Whether terminals paint no ground of their own, so what the theme draws behind them shows through their text. */
  clear?: boolean;
  /** Per mode, the share of their strength the colours a program names in full keep, as `terminal/turn.ts` softens them. */
  tone?: Partial<Record<Shade, number>>;
}

export interface Theme extends Manifest {
  id: string;
}

/** How every terminal is drawn, as xterm.js takes it. */
interface TerminalLook {
  theme: ITheme;
  allowTransparency: boolean;
  minimumContrastRatio: number;
  fontFamily: string;
  fontSize: number;
  lineHeight: number;
}

/** A look on the page: what was asked for, and the theme, mode and painter it came to. */
export interface Look {
  appearance: Appearance;
  wanted: Appearance;
  theme: Theme;
  mode: Shade;
  painter: Painter;
  terminal: TerminalLook;
  tone: Tone | null;
}

const KEPT = "look"; // What `boot.js` reads, as `noema-deck-look`, to open in the last run's look.
const dark = matchMedia("(prefers-color-scheme: dark)");
const root = document.documentElement;

const manifests = import.meta.glob<Manifest>("../../themes/*/theme.json", { eager: true, import: "default" });
const painters = import.meta.glob<Painter>("../../themes/*/map.ts", { eager: true, import: "default" });
const idOf = (path: string) => path.split("/").at(-2)!;

/** Every theme by its folder name, with its manifest: Noema, the default, then the rest by name. */
export const themes = new Map(
  Object.entries(manifests)
    .map(([path, manifest]): [string, Theme] => [idOf(path), { id: idOf(path), ...manifest }])
    .sort(([a], [b]) => Number(b === "noema") - Number(a === "noema")),
);

/** What is on the page now, and the appearance last asked for, which may still be on its way. */
export const look: { [Part in keyof Look]: Look[Part] | null } = { appearance: null, wanted: null, theme: null, mode: null, painter: null, terminal: null, tone: null };

const watchers: ((look: Look) => void)[] = [];
let turn = 0; // The latest change asked for, so an older one that finishes later is dropped.

/** Calls `watcher` with the look each time it changes. */
export const watch = (watcher: (look: Look) => void) => watchers.push(watcher);

/** The colour behind a look's terminals, solid, also where the terminals themselves paint none. */
export const groundOf = (shown: { theme: Theme | null; mode: Shade | null }) => (shown.mode ? shown.theme?.terminal[shown.mode].background : undefined);

/** The mode a theme is shown in: the one asked for, or the theme's own when it has only one. */
export function modeOf(theme: Theme, mode: Mode): Shade {
  const wanted = mode === "system" ? (dark.matches ? "dark" : "light") : mode;
  return theme.modes.includes(wanted) ? wanted : theme.modes[0];
}

/** A typeface's name as a style sheet takes it: quoted when it has spaces and no quotes or commas of its own. */
const family = (name: string) => (/\s/.test(name) && !/[",']/.test(name) ? `"${name}"` : name);

/** Puts an appearance on the page. */
export async function apply(appearance: Appearance) {
  const mine = (turn += 1);
  look.wanted = appearance;
  const theme = themes.get(appearance.theme) ?? themes.get("noema")!;
  const mode = modeOf(theme, appearance.mode);
  const sheet = $("theme");
  const href = `themes/${theme.id}/theme.css`;
  if (sheet.getAttribute("href") !== href) {
    await new Promise<unknown>((loaded) => {
      sheet.onload = sheet.onerror = loaded;
      sheet.setAttribute("href", href);
    });
  }
  const painter = painters[`../../themes/${theme.id}/map.ts`];
  if (mine !== turn) return;

  const fonts = {
    "--font-ui": appearance.interface_font && `${family(appearance.interface_font)}, system-ui, sans-serif`,
    "--font-mono": appearance.terminal_font && `${family(appearance.terminal_font)}, monospace`,
  };
  for (const [name, value] of Object.entries(fonts)) {
    if (value) root.style.setProperty(name, value);
    else root.style.removeProperty(name);
  }
  Object.assign(root.dataset, { theme: theme.id, mode });

  const mono = getComputedStyle(root).getPropertyValue("--font-mono").trim();
  await document.fonts.load(`${appearance.terminal_size}px ${mono}`).catch(() => {});
  if (mine !== turn) return;
  const own = theme.terminal[mode];
  const clear = Boolean(theme.clear) && HEX.test(own.background ?? "");
  const terminal = {
    // A theme that draws behind its terminals has them paint no ground. The
    // colour stays, at no strength, for what is measured against it.
    theme: clear ? { ...own, background: `${own.background}00` } : own,
    allowTransparency: clear,
    // On a light ground, text a prompt colours too close to it is shifted
    // until it reads, as VS Code does. A dark ground shows a program's own
    // colours as they are, so an editor's colour scheme stays true.
    minimumContrastRatio: mode === "light" ? 4.5 : 1,
    fontFamily: mono,
    fontSize: appearance.terminal_size,
    lineHeight: appearance.line_height,
  };
  const tone = toneFor(theme.tone?.[mode], own.background);
  const shown: Look = { appearance, wanted: appearance, theme, mode, painter, terminal, tone };
  Object.assign(look, shown);
  // Unkept, the next run opens in the default look until the core answers.
  keep(KEPT, JSON.stringify({ theme: theme.id, mode, fonts }));
  for (const watcher of watchers) watcher(shown);
}

// Following the system between light and dark.
dark.addEventListener("change", () => {
  if (look.appearance?.mode === "system") apply(look.appearance);
});
