// Interface for Noema Deck. The core owns every rule; this file sends requests,
// hands each snapshot to the map and fills the lists around it.

import { FitAddon } from "@xterm/addon-fit";
import { SearchAddon } from "@xterm/addon-search";
import { UnicodeGraphemesAddon } from "@xterm/addon-unicode-graphemes";
import { WebglAddon } from "@xterm/addon-webgl";
import { type IBuffer, type ILink, type IMarker, Terminal } from "@xterm/xterm";
import { $, button, type Child, dragging, el, keep, kept, targetOf } from "./dom";
import { checkHosts, closeConnect, drawHosts, listedHosts, openConnect, setupHosts } from "./hosts";
import { MapView } from "./map";
import { actionFor, label as labelKeys, mac, setMoved } from "./keys";
import { restyleMonitor, setupMonitor, showMonitor, watchHost } from "./monitor";
import { menu, menuItem, menuRule } from "./panel";
import { setupProfile, showProfile } from "./profile";
import { closeSettings, openSettings, setupSettings } from "./settings";
import { KNOWN, Status, waits } from "./status";
import { focusFilter, followContext, inEditor, openTarget, restoreSide, saveDoc, sectionShown, setupSide, showSection, sideKey, toggleSection, toggleSide } from "./side";
import { setupUsage } from "./usage";
import { apply, look, themes, watch } from "./theme";
import "./tip";
import type { Agent, Direction, Domain, DomainId, FilesReply, Hit, HostsReply, Layout, MissingSession, PaneId, PaneReply, Session, SessionKey, Snapshot, Target } from "./types";
import { turnCells, turnedPalette, turnText } from "./turn";
import { type CompositionHelper, coreOf } from "./xterm";

/** An open pane: a terminal that runs an agent on a session, or a shell. */
export interface Pane {
  serial: number; // Its own number, which names it in the layout.
  id: PaneId | null; // The core's number for it, once its process runs.
  key: string | null; // Its session, or null for a shell and for a session not yet started.
  keeper: string | null; // The name of the process that holds its terminal, and may outlive Deck.
  replaying?: boolean; // Whether it is drawing what its keeper kept, whose questions are long answered.
  agent: Agent | undefined;
  folder: string | null | undefined;
  shell?: boolean;
  name?: string; // What a shell was renamed to.
  host?: string; // The host it runs on, over SSH. This machine when none.
  node: HTMLElement; // Its terminal, which shows while its tab is in front.
  tab: HTMLElement; // Its tab in its group's strip.
  title: HTMLElement;
  mood: HTMLElement; // The mark on its tab that shows how it is doing.
  hint?: string; // What its tab says under the pointer.
  tools: HTMLElement; // Its folder and its own buttons, which its group's strip shows while it is in front.
  sub: HTMLElement;
  locate: HTMLElement;
  again: HTMLElement;
  sides: Record<"changes" | "files", HTMLElement>; // Its buttons that show the side panel's sections for it.
  dots: HTMLElement[]; // Its marks in the lists, which show how it is doing.
  term: Terminal;
  fit: FitAddon;
  search: SearchAddon;
  find: { node: HTMLElement; input: HTMLInputElement; count: HTMLElement; colours?: string };
  watch: ResizeObserver;
  status: Status;
  sent: Promise<unknown>; // The last keystroke on its way.
  wheel: number; // What is left of a line the wheel turned.
  born: number; // When its process started.
  heard: number; // When it last printed.
  ended: boolean;
  unseen?: boolean; // Whether it printed out of sight.
  fresh?: boolean; // Whether it finished out of sight.
  hears?: boolean; // Whether its program asked to hear of light and dark.
  light?: boolean; // Whether it started in light mode.
  turned?: boolean; // Whether its colours are turned over for the other mode.
  cut?: string; // The start of a colour sequence its program has yet to finish.
  located?: Map<string, { path: string | null; at: number }>; // What the paths in its text name.
  held?: Held; // What its program drew since its size changed, kept off the screen.
  resized?: number; // When its size last changed.
}

/** Where a reader is in a pane's scrollback, from `placeOf`, or null at its foot. */
type Place = {
  mark: IMarker | undefined; // On the line at the top of the view, which xterm.js moves as it wraps lines again.
  into: number; // How many rows of that line are above the view.
  words: string | null; // The start of the first row in view with words, for when the scrollback is cleared and the mark with it.
  offset: number; // How far into the view that row is.
  fromFoot: number; // How far the view is from the foot.
} | null;

/** What a pane's program drew since its size changed, and where the reader was then. */
type Held = { place: Place; top: number; data: string; timer: number; until: number };

/** What a row shows of a session, or of a shell, which has only a title and a folder. */
type Listed = Session | { title: string; folder: string | null | undefined; domains: DomainId[]; host?: string; agent?: undefined; id?: undefined; updated?: undefined };

/** A row of a list that `fillRows` keeps: what it shows, and how it is brought up to date. */
type Row = HTMLElement & { shows?: string; mark?: () => void };
type Wanted = [shows: string, make: () => Row];

/** A tiling: one part, or a split of tilings side by side ("row") or one above another ("column"). */
type Tiling<Part> = Part | { dir: Direction; items: Tiling<Part>[]; sizes: number[] };
/**
 * How the open panes tile. Each place on screen holds a group of tabs, of
 * which the one in front shows. A split turns into a group in place, and
 * back, so each says what the other holds.
 */
type Leaf = { tabs: Pane[]; front: Pane; box?: Box; dir?: undefined; items?: undefined; sizes?: undefined };
type Split = { tabs?: undefined; front?: undefined; box?: undefined; dir: Direction; items: Tile[]; sizes: number[] };
type Tile = Leaf | Split;
/** A group on the page: its box, the empty part of its strip, and where the strip shows the front tab's tools. */
type Box = { node: HTMLElement; gap: HTMLElement; slot: HTMLElement };
/** A group as kept for the next run: its panes by their place among the open ones. */
type Kept = { tabs: number[]; front: number };

/**
 * Where a pane goes on screen: a tab in the active pane's group, a group of
 * its own beside or below it, or either by another pane, the tab at place `at`.
 */
type Spot = Direction | "tab" | { how?: Direction | "tab"; before?: boolean; target?: Pane | null; at?: number };
type Rect = Pick<DOMRect, "left" | "top" | "right" | "bottom">;

/** What is carried: a session, a pane, or `assignOnly` a session that only a domain takes. */
interface Carried {
  pane?: Pane;
  session?: Session;
  assignOnly?: boolean;
}

/** Where a carry would land: on a domain, or in the terminal, over an area or by a pane. */
interface Drop {
  domain?: DomainId;
  row?: HTMLElement;
  rect?: Rect;
  target?: Pane;
  how?: Direction | "tab";
  before?: boolean;
  at?: number;
}

/** The snapshot on the page. Until the core first answers, it holds only empty lists. */
type Drawn = Partial<Snapshot> & Pick<Snapshot, "domains" | "links" | "sessions" | "missing" | "waiting" | "panes">;
type View = "map" | "shell" | "monitor";

const tauri = window.__TAURI__;
// The narrowest, usual and widest a part beside the map can be dragged.
const WIDTHS = { list: [200, 264, 520], panel: [260, 320, 560] };
type Side = keyof typeof WIDTHS;
const MAP_ROOM = 240; // The least width the list and the panel leave the map.
// The sizes the window can be zoomed to, as multiples of its actual size.
const ZOOMS = [0.67, 0.75, 0.8, 0.9, 1, 1.1, 1.25, 1.5, 1.75, 2];
/** How long Deck waits on a pane, in milliseconds. The self-test shortens these and waits each one out. */
export const timing = {
  quiet: 3000, // Without output before an open session counts as quiet.
  linger: 2000, // A pane whose process ends sooner stays up, so what it printed can be read.
  settle: 5000, // A new pane spends drawing itself before its output counts as news.
};
// Milliseconds a pane waits, after its size changes, for its program to start
// drawing again, for it to stop, and at most, before it shows what was drawn.
// A program that clears its scrollback later than `start`, but within `late`,
// is drawing again too.
const REDRAW = { start: 250, quiet: 100, most: 800, late: 2000 };
const REREAD = 10000; // Milliseconds between readings of the agents' sessions while some are open.
const CLICK = 220; // Milliseconds a click on a session waits, in case it is the first of a double click.
const SHOWN = 8; // Sessions a domain in the list shows before it offers the rest.
// Icons are drawn here, sixteen units square, so a button needs no word.
const ICONS = {
  close: "M4 4l8 8M12 4l-8 8",
  right: "M2.5 3.5h11v9h-11zM8 3.5v9",
  down: "M2.5 3.5h11v9h-11zM2.5 8h11",
  again: "M12.4 8.6a4.5 4.5 0 1 1-1.2-3.7M12.6 2.6v2.7H9.9",
  locate: "M8 14s4-3.6 4-7a4 4 0 0 0-8 0c0 3.4 4 7 4 7zM8 8.4a1.4 1.4 0 1 0 0-2.8 1.4 1.4 0 0 0 0 2.8z",
  add: "M8 3.5v9M3.5 8h9",
  fold: "M4.5 6.2l3.5 3.6 3.5-3.6",
  previous: "M4.5 9.8L8 6.2l3.5 3.6",
  unfoldAll: "M5 6l3-3 3 3M5 10l3 3 3-3",
  folder: "M2 4.6c0-.6.4-1.1 1-1.1h3.2l1.5 1.6H13c.6 0 1 .4 1 1v6.3c0 .6-.4 1.1-1 1.1H3c-.6 0-1-.5-1-1.1z",
  folderOpen: "M2 12.4V4.6c0-.6.4-1.1 1-1.1h3.2l1.5 1.6H12c.6 0 1 .4 1 1v1.1M2 12.4l1.6-4.7c.1-.4.5-.7 1-.7h9.1c.5 0 .8.5.7 1l-1.3 4.4H2z",
  shell: "M4 3h8a2 2 0 0 1 2 2v6a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2zM5 6.5L6.8 8 5 9.5M8.5 10H11",
  foldAll: "M5 3l3 3 3-3M5 13l3-3 3 3",
  file: "M4.5 2.5h4.6l2.9 2.9v8.1h-7.5zM9 2.5v3h3",
  outside: "M9.5 2.5h4v4M13.5 2.5L8 8M11.5 9.5v3c0 .6-.4 1-1 1h-7c-.6 0-1-.4-1-1v-7c0-.6.4-1 1-1h3",
  changes: "M3.5 2.5h9v11h-9zM8 5v4M6 7h4M6 11h4",
  eye: "M1.8 8s2.3-4.3 6.2-4.3S14.2 8 14.2 8s-2.3 4.3-6.2 4.3S1.8 8 1.8 8zM8 9.8a1.8 1.8 0 1 0 0-3.6 1.8 1.8 0 0 0 0 3.6z",
  code: "M5.5 4.5L2 8l3.5 3.5M10.5 4.5L14 8l-3.5 3.5M9 3l-2 10",
  diff: "M5 2.5v7M5 9.5a1.8 1.8 0 1 0 0 3.6 1.8 1.8 0 0 0 0-3.6zM11 6.5a1.8 1.8 0 1 0 0-3.6 1.8 1.8 0 0 0 0 3.6zM11 6.5c0 2.4-2.2 3.2-6 3.2",
  outline: "M3 4h.01M3 8h.01M3 12h.01M6 4h7M6 8h7M6 12h7",
  host: "M3.4 2.8h9.2c.8 0 1.4.6 1.4 1.4v1.6c0 .8-.6 1.4-1.4 1.4H3.4c-.8 0-1.4-.6-1.4-1.4V4.2c0-.8.6-1.4 1.4-1.4zM3.4 8.8h9.2c.8 0 1.4.6 1.4 1.4v1.6c0 .8-.6 1.4-1.4 1.4H3.4c-.8 0-1.4-.6-1.4-1.4v-1.6c0-.8.6-1.4 1.4-1.4zM4.6 5h.1M4.6 11h.1",
  monitor: "M1.8 8.5h2.6l1.7-4.5 3 8 1.7-3.5h3.4",
  edit: "M3 13l.6-2.9 7.1-7.1a1.4 1.4 0 0 1 2 0l.3.3a1.4 1.4 0 0 1 0 2L5.9 12.4zM9.5 4.2l2.3 2.3",
  trash: "M3 4.5h10M6.4 4.5V3.3c0-.4.4-.8.8-.8h1.6c.4 0 .8.4.8.8v1.2M4.4 4.5l.5 8c0 .6.5 1 1.1 1h4c.6 0 1.1-.4 1.1-1l.5-8M6.8 7v4M9.2 7v4",
  more: "M3.5 8h.01M8 8h.01M12.5 8h.01",
};

/** The list's parts, in the order they come in until a person moves them. */
const PARTS = ["open", "hosts", "tree"] as const;
type Part = (typeof PARTS)[number];
const PART_NAMES: Record<Part, string> = { open: "Open", hosts: "Hosts", tree: "Domains" };

/** The agents a session can run in, by the name the core uses. */
const AGENTS: Record<Agent, string> = { claude: "Claude Code", codex: "Codex", antigravity: "Antigravity" };

// Each agent's logo on a 24-unit square, from Simple Icons (CC0). Antigravity's
// is in colour, so the page holds it once as `#logo-antigravity`. The marks
// belong to Anthropic, OpenAI and Google.
const LOGOS: Partial<Record<Agent, string>> = {
  claude: "m4.7144 15.9555 4.7174-2.6471.079-.2307-.079-.1275h-.2307l-.7893-.0486-2.6956-.0729-2.3375-.0971-2.2646-.1214-.5707-.1215-.5343-.7042.0546-.3522.4797-.3218.686.0608 1.5179.1032 2.2767.1578 1.6514.0972 2.4468.255h.3886l.0546-.1579-.1336-.0971-.1032-.0972L6.973 9.8356l-2.55-1.6879-1.3356-.9714-.7225-.4918-.3643-.4614-.1578-1.0078.6557-.7225.8803.0607.2246.0607.8925.686 1.9064 1.4754 2.4893 1.8336.3643.3035.1457-.1032.0182-.0728-.164-.2733-1.3539-2.4467-1.445-2.4893-.6435-1.032-.17-.6194c-.0607-.255-.1032-.4674-.1032-.7285L6.287.1335 6.6997 0l.9957.1336.419.3642.6192 1.4147 1.0018 2.2282 1.5543 3.0296.4553.8985.2429.8318.091.255h.1579v-.1457l.1275-1.706.2368-2.0947.2307-2.6957.0789-.7589.3764-.9107.7468-.4918.5828.2793.4797.686-.0668.4433-.2853 1.8517-.5586 2.9021-.3643 1.9429h.2125l.2429-.2429.9835-1.3053 1.6514-2.0643.7286-.8196.85-.9046.5464-.4311h1.0321l.759 1.1293-.34 1.1657-1.0625 1.3478-.8804 1.1414-1.2628 1.7-.7893 1.36.0729.1093.1882-.0183 2.8535-.607 1.5421-.2794 1.8396-.3157.8318.3886.091.3946-.3278.8075-1.967.4857-2.3072.4614-3.4364.8136-.0425.0304.0486.0607 1.5482.1457.6618.0364h1.621l3.0175.2247.7892.522.4736.6376-.079.4857-1.2142.6193-1.6393-.3886-3.825-.9107-1.3113-.3279h-.1822v.1093l1.0929 1.0686 2.0035 1.8092 2.5075 2.3314.1275.5768-.3218.4554-.34-.0486-2.2039-1.6575-.85-.7468-1.9246-1.621h-.1275v.17l.4432.6496 2.3436 3.5214.1214 1.0807-.17.3521-.6071.2125-.6679-.1214-1.3721-1.9246L14.38 17.959l-1.1414-1.9428-.1397.079-.674 7.2552-.3156.3703-.7286.2793-.6071-.4614-.3218-.7468.3218-1.4753.3886-1.9246.3157-1.53.2853-1.9004.17-.6314-.0121-.0425-.1397.0182-1.4328 1.9672-2.1796 2.9446-1.7243 1.8456-.4128.164-.7164-.3704.0667-.6618.4008-.5889 2.386-3.0357 1.4389-1.882.929-1.0868-.0062-.1579h-.0546l-6.3385 4.1164-1.1293.1457-.4857-.4554.0608-.7467.2307-.2429 1.9064-1.3114Z",
  codex: "M22.2819 9.8211a5.9847 5.9847 0 0 0-.5157-4.9108 6.0462 6.0462 0 0 0-6.5098-2.9A6.0651 6.0651 0 0 0 4.9807 4.1818a5.9847 5.9847 0 0 0-3.9977 2.9 6.0462 6.0462 0 0 0 .7427 7.0966 5.98 5.98 0 0 0 .511 4.9107 6.051 6.051 0 0 0 6.5146 2.9001A5.9847 5.9847 0 0 0 13.2599 24a6.0557 6.0557 0 0 0 5.7718-4.2058 5.9894 5.9894 0 0 0 3.9977-2.9001 6.0557 6.0557 0 0 0-.7475-7.0729zm-9.022 12.6081a4.4755 4.4755 0 0 1-2.8764-1.0408l.1419-.0804 4.7783-2.7582a.7948.7948 0 0 0 .3927-.6813v-6.7369l2.02 1.1686a.071.071 0 0 1 .038.052v5.5826a4.504 4.504 0 0 1-4.4945 4.4944zm-9.6607-4.1254a4.4708 4.4708 0 0 1-.5346-3.0137l.142.0852 4.783 2.7582a.7712.7712 0 0 0 .7806 0l5.8428-3.3685v2.3324a.0804.0804 0 0 1-.0332.0615L9.74 19.9502a4.4992 4.4992 0 0 1-6.1408-1.6464zM2.3408 7.8956a4.485 4.485 0 0 1 2.3655-1.9728V11.6a.7664.7664 0 0 0 .3879.6765l5.8144 3.3543-2.0201 1.1685a.0757.0757 0 0 1-.071 0l-4.8303-2.7865A4.504 4.504 0 0 1 2.3408 7.872zm16.5963 3.8558L13.1038 8.364 15.1192 7.2a.0757.0757 0 0 1 .071 0l4.8303 2.7913a4.4944 4.4944 0 0 1-.6765 8.1042v-5.6772a.79.79 0 0 0-.407-.667zm2.0107-3.0231l-.142-.0852-4.7735-2.7818a.7759.7759 0 0 0-.7854 0L9.409 9.2297V6.8974a.0662.0662 0 0 1 .0284-.0615l4.8303-2.7866a4.4992 4.4992 0 0 1 6.6802 4.66zM8.3065 12.863l-2.02-1.1638a.0804.0804 0 0 1-.038-.0567V6.0742a4.4992 4.4992 0 0 1 7.3757-3.4537l-.142.0805L8.704 5.459a.7948.7948 0 0 0-.3927.6813zm1.0976-2.3654l2.602-1.4998 2.6069 1.4998v2.9994l-2.5974 1.4997-2.6067-1.4997Z",
};

/**
 * Fills a segmented control with a button per agent, the `chosen` one on, and
 * first a button for every agent when `all` names it. `pick` gets the agent
 * clicked, or null for every agent.
 */
function agentChoice(box: HTMLElement, chosen: Agent | null, pick: (agent: Agent | null) => void, all?: string, only?: Agent) {
  const choices: [Agent | null, string][] = [...(all ? [[null, all] as [null, string]] : []), ...(Object.entries(AGENTS) as [Agent, string][])];
  box.replaceChildren(...choices.map(([agent, name]) => {
    const option = el("button", { type: "button" }, ...(agent ? [agentMark(agent)] : []), name);
    option.classList.toggle("on", agent === chosen);
    option.setAttribute("aria-pressed", String(agent === chosen));
    // With `only`, the others cannot be chosen, and say why under the pointer.
    option.disabled = Boolean(only) && agent !== only;
    if (option.disabled) option.title = `On a host, Deck starts ${AGENTS[only!]} sessions for now`;
    option.addEventListener("click", () => {
      agentChoice(box, agent, pick, all, only);
      pick(agent);
    });
    return option;
  }));
}

/** The logo of the agent a session runs in, or a terminal window for a shell, a machine for one on a host. */
function agentMark(agent?: Agent, host?: string) {
  const artwork = agent && document.getElementById(`logo-${agent}`);
  const logo = agent && LOGOS[agent];
  if (!agent || (!artwork && !logo)) {
    const mark = icon(host ? "host" : "shell");
    mark.classList.add("agent", "shell");
    return mark;
  }
  const mark = svg("svg");
  mark.setAttribute("viewBox", "0 0 24 24");
  const shape = svg(artwork ? "use" : "path");
  if (artwork) shape.setAttribute("href", `#${artwork.id}`);
  else if (logo) shape.setAttribute("d", logo);
  mark.append(shape);
  mark.classList.add("agent", "logo", agent);
  return mark;
}

const svg = (name: string) => document.createElementNS("http://www.w3.org/2000/svg", name);

function icon(name: keyof typeof ICONS) {
  const drawn = svg("svg");
  drawn.setAttribute("viewBox", "0 0 16 16");
  const path = svg("path");
  path.setAttribute("d", ICONS[name]);
  drawn.append(path);
  if (name === "more") drawn.classList.add("dots");
  return drawn;
}

export const map = new MapView($("map"));

const NOTHING: Drawn = { domains: [], links: [], sessions: [], missing: [], waiting: [], panes: { open: [], layout: null } };

export const state = {
  snapshot: NOTHING,
  view: "map" as View,
  listed: true, // Whether the session list is showing.
  widths: { list: WIDTHS.list[1], panel: WIDTHS.panel[1] },
  zoom: 1, // How large the window is drawn, one of `ZOOMS`.
  focus: null as DomainId | null, // ID of the focused domain.
  nested: false, // Whether the panel includes sessions of subdomains.
  query: "",
  picked: new Set<string>(), // Keys of the sessions ticked in the history picker.
  pickAgent: null as Agent | null, // The agent whose sessions the history picker shows, or null for every agent.
  // Domains unfolded in the list, each by its path from a root domain, such as
  // "3/7", since a domain with two parents appears under both.
  unfolded: new Set<string>(),
  more: new Set<string>(), // Paths whose domain shows every one of its sessions.
  folded: new Set<string>(), // Parts of the list folded away: "open", "tree".
  // The list's parts in the person's order, and those they took out.
  parts: { order: [...PARTS] as Part[], hidden: new Set<Part>() },
};

let drawn = ""; // The snapshot on screen, as the text it arrived in.

// Requests

/**
 * Sends one request down a route: "map" for domains and sessions, "pane" for a
 * terminal, "usage" for the tokens the agents used, "limits" for how much of
 * each plan is used, "search" for the sessions in which a phrase was said,
 * "monitor" for what the machine is doing, "fonts" for the installed typefaces.
 */
export async function send<Reply = unknown>(route: string, request: unknown): Promise<Reply> {
  if (tauri) {
    try {
      return await tauri.core.invoke<Reply>(route, { request });
    } catch (error) {
      throw new Error(String(error));
    }
  }
  const response = await fetch(`/${route}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(request),
  });
  const body = await response.json();
  if (!response.ok) throw new Error(body.error);
  return body;
}

let mapping: Promise<unknown> = Promise.resolve(); // The map request last sent, which the next one waits for.

/**
 * Sends a map request once the one before it is answered. Sent at once, a
 * later change could reach the core first and be undone by an earlier one,
 * and an older snapshot could be drawn over a newer one.
 */
function call(command: string, args?: object) {
  const reply = mapping.then(() => send<Snapshot>("map", args ? { command, args } : { command }));
  mapping = reply.catch(() => {});
  return reply;
}
const paneCall = (command: string, args: object) => send<PaneReply>("pane", { command, args });

/** Sends a request and draws the answer. Resolves to false when it is refused. */
async function run(command: string, args?: object) {
  let snapshot: Snapshot;
  try {
    snapshot = await call(command, args);
  } catch (error) {
    toast((error as Error).message);
    return false;
  }
  // A new session whose agent has chosen its ID goes by that ID from now on.
  for (const [given, chosen] of snapshot.replaced ?? []) {
    for (const pane of panes.filter((pane) => pane.key === keyOf(given))) {
      pane.key = keyOf(chosen);
      rememberSoon();
    }
  }
  // Most refreshes find nothing new, and then nothing is drawn again.
  const text = JSON.stringify(snapshot);
  if (text !== drawn) {
    [drawn, state.snapshot] = [text, snapshot];
    render();
  }
  if (JSON.stringify(snapshot.appearance) !== JSON.stringify(look.wanted)) await apply(snapshot.appearance);
  return true;
}

// Helpers

const keyOf = (session: Partial<SessionKey>) => `${session.agent}/${session.id}`;
const refOf = (session: SessionKey): SessionKey => ({ agent: session.agent, id: session.id });
const domainById = (id: DomainId | null) => state.snapshot.domains.find((domain) => domain.id === id);
const sessionByKey = (key?: string | null) => state.snapshot.sessions.find((session) => keyOf(session) === key);

/** The sessions in which a phrase was said, as the core last answered: the phrase, to a session's key, to where it was said. */
const said = new Map<string, Map<string, Hit>>();
const SEEK = 200; // Milliseconds a search waits for typing to pause before it asks.
let seeking = 0; // The search that waits for typing to pause.
const phraseOf = (query: string) => query.trim().toLowerCase();
/** Where a search's phrase was said in a session, if it was. */
const hitOf = (session: Partial<SessionKey>, query: string) => said.get(phraseOf(query))?.get(keyOf(session));
/** Whether a search keeps a session: by its title, folder or agent, or by what was said in it. */
const matches = (session: Listed, query: string) =>
  `${session.title}\n${session.folder ?? ""}\n${AGENTS[session.agent!]}`.toLowerCase().includes(phraseOf(query)) || Boolean(hitOf(session, query));

/**
 * Asks in which sessions a search's phrase was said, once typing pauses, and
 * draws again when the answer comes. Titles match at once, without waiting.
 */
function seek(query: string, draw: () => void) {
  const phrase = phraseOf(query);
  clearTimeout(seeking);
  if (phrase.length < 2 || said.has(phrase)) return;
  seeking = setTimeout(async () => {
    const hits = await send<Hit[]>("search", { text: phrase }).catch((): Hit[] => []);
    said.set(phrase, new Map(hits.map((hit) => [keyOf(hit), hit])));
    draw();
  }, SEEK);
}

/**
 * A search begins: what was found before is forgotten, as the sessions have
 * gone on since, and the core reads what was said meanwhile, so the first
 * answer need not wait for it.
 */
function beginSearch() {
  said.clear();
  send("search", { text: "" }).catch(() => {});
}

/** The place a phrase was said, with the phrase marked. `lead` bounds the characters shown before it, so it stays in sight in a narrow row. */
function saidLine(hit: Hit, lead = Infinity) {
  const before = [...hit.before];
  const cut = before.length > lead ? `…${before.slice(-lead).join("").trimStart()}` : hit.before;
  const line = el("span", { className: "said" }, cut, el("mark", { textContent: hit.found }), hit.after);
  line.title = `Said ${hit.count === 1 ? "once" : `${hit.count} times`}: ${hit.before}${hit.found}${hit.after}`;
  return line;
}

function ago(seconds: number) {
  const elapsed = Date.now() / 1000 - seconds;
  if (elapsed < 3600) return `${Math.max(1, Math.round(elapsed / 60))}m`;
  if (elapsed < 86400) return `${Math.round(elapsed / 3600)}h`;
  if (elapsed < 30 * 86400) return `${Math.round(elapsed / 86400)}d`;
  return new Date(seconds * 1000).toLocaleDateString(undefined, { month: "short", day: "numeric" });
}

/**
 * Fills a list of sessions with rows, each given as what it shows and how to
 * make it, and leaves in place every row already there that shows the same.
 * A row's `mark`, if it has one, brings it up to date.
 * Rows out of sight are not laid out, and the list knows how tall one is only
 * while it stays in the list. Made again, the rows above the reader would take
 * a guessed height, and the list would slide under them at every refresh.
 */
function fillRows(list: HTMLElement, wanted: Wanted[]) {
  const there = new Map(([...list.children] as Row[]).map((row) => [row.shows, row]));
  const rows = wanted.map(([shows, make]) => there.get(shows) ?? Object.assign(make(), { shows }));
  // The rows no longer wanted go first, so the ones kept need not move around them: a row moved is forgotten as one made anew is.
  const kept = new Set(rows);
  for (const row of [...list.children] as Row[]) if (!kept.has(row)) row.remove();
  rows.forEach((row, at) => list.children[at] !== row && list.insertBefore(row, list.children[at] ?? null));
  // What passes without the session changing, such as its age, is written again on the rows kept.
  for (const row of rows) row.mark?.();
}

/** What a session's row shows, as text: the session, the names of its domains, and `more`. */
const shownOf = (session: Session | MissingSession, ...more: unknown[]) => JSON.stringify([session, session.domains.map((id) => domainById(id)?.name), ...more]);

/** A button showing `content`, a word or an icon, that says `label` when asked. */
/** Shows a message: a refusal, or with `action` a calm note offering one step, such as undoing. */
let toasted = 0; // The message on screen, until it is put away.

function toast(message: string, action?: { label: string; act: () => unknown }) {
  const [text, offer] = $("toast").children;
  text.textContent = message;
  offer.hidden = !action;
  $("toast").classList.toggle("calm", Boolean(action));
  if (action) {
    offer.textContent = action.label;
    offer.onclick = () => {
      $("toast").hidden = true;
      action.act();
    };
  }
  $("toast").hidden = false;
  clearTimeout(toasted);
  toasted = setTimeout(() => ($("toast").hidden = true), action ? 8000 : 5000);
}


// Views: the map, the terminals or the monitor fill the window, with the session list beside each

const freeLeft = () => (state.listed ? state.widths.list : 0);
const freeRight = () => innerWidth - ($("panel").hidden ? 0 : state.widths.panel);
const fit = () => map.fit(freeLeft(), freeRight());
/** ID of the domain drawn under a screen point, unless something covers the map there. */
const domainUnder = (x: number, y: number) => (document.elementFromPoint(x, y) === $("map") ? map.domainAt(x, y) : null);

export function show(view: View) {
  state.view = view;
  const shell = view === "shell";
  $("shell").hidden = !shell;
  for (const name of ["map", "shell", "monitor"]) $(`show-${name}`).classList.toggle("on", view === name);
  $("views").dataset.view = view;
  document.body.classList.toggle("on-map", view === "map");
  document.body.classList.toggle("on-shell", shell);
  showMonitor(view === "monitor");
  renderPanel();
  if (!shell) (document.activeElement as HTMLElement | null)?.blur();
  arrange();
}

export function showList(listed: boolean) {
  state.listed = listed;
  document.body.classList.toggle("listed", listed);
  $("toggle-list").classList.toggle("on", listed);
  keep("list", listed ? "shown" : "hidden");
}

/**
 * The narrowest a part is drawn. The list is never narrower than the window's
 * buttons, the list's toggle and the view switch at its top, which would
 * otherwise hang over its edge; the window's buttons take less of the page as
 * it is zoomed.
 */
function leastOf(part: Side) {
  if (part !== "list") return WIDTHS[part][0];
  const chrome = $("chrome");
  const room = parseFloat(getComputedStyle(chrome).getPropertyValue("--chrome"));
  return Math.max(WIDTHS.list[0], Math.ceil(chrome.getBoundingClientRect().left + room) + 8);
}

/** Sets the width of the session list or the domain panel, or puts it back to the usual one. */
export function setWidth(part: Side, width?: number) {
  const [least, usual, most] = WIDTHS[part];
  state.widths[part] = Math.round(Math.min(most, Math.max(least, width || usual)));
  keep(`${part}-width`, state.widths[part]);
  fitWidths();
}

/**
 * Draws the list and the panel at their widths, narrowed as far as their
 * least while a small window would leave the map too little room. The width
 * chosen is kept as it is, so a list widened for the buttons at one zoom is
 * as narrow as before at another.
 */
function fitWidths() {
  const spare = innerWidth - MAP_ROOM - state.widths.list - state.widths.panel;
  for (const part of ["panel", "list"] as const) {
    const width = Math.max(leastOf(part), state.widths[part] + Math.min(0, spare / 2));
    document.body.style.setProperty(`--${part}`, `${Math.round(width)}px`);
  }
}

addEventListener("resize", fitWidths);

// Each edge drags to resize, and a double click puts it back.
// A drag stops at what the list can be drawn at, so the edge never leaves the pointer.
dragging($("list-edge"), (event) => setWidth("list", Math.max(leastOf("list"), event.clientX)));
dragging($("panel-edge"), (event) => setWidth("panel", innerWidth - event.clientX));
$("list-edge").addEventListener("dblclick", () => setWidth("list"));
$("panel-edge").addEventListener("dblclick", () => setWidth("panel"));

function focus(id: DomainId | null) {
  Object.assign(state, { focus: id, nested: false });
  map.mark({ focus: id });
  renderPanel();
  renderList();
  const domain = domainById(id);
  if (domain) map.bring(domain.x, domain.y, (freeLeft() + freeRight()) / 2, innerHeight / 2);
}

// Drawing

/** Draws a new snapshot. */
function render() {
  const { domains, links } = state.snapshot;
  setMoved(state.snapshot.shortcuts ?? {});
  showProfile(state.snapshot.profile);
  if (state.focus !== null && !domainById(state.focus)) state.focus = null;
  map.chart(domains, links);
  map.mark({ focus: state.focus });
  renderPanel();
  renderList();
  if (!$("picker").hidden) renderPicker();
  $("empty").hidden = domains.length > 0;
  for (const pane of panes) {
    if (!pane.title.querySelector("input")) pane.title.textContent = paneName(pane);
  }
}

/** Where a pane runs, for its strip: its folder, after its host when it is on one. */
const whereOf = (host: string | undefined, folder: string | null | undefined) => (host ? `${host}:${folder || "~"}` : folder ?? "");

/** What runs in a pane or behind a row, and where: `Claude Code on lab · ~/work`. */
const sourceOf = (agent: Agent | undefined, host: string | undefined, folder: string | null | undefined) =>
  `${AGENTS[agent!] ?? "Shell"}${host ? ` on ${host}` : ""} · ${folder || "No folder"}`;

/** What a pane is called: its session's title, or the name given to its shell. */
function paneName(pane: Pane): string {
  return sessionByKey(pane.key)?.title ?? pane.name ?? (pane.shell ? (pane.host ?? "Shell") : "New session");
}

/** The name a pane or a session goes by, and how a new one is given to it. */
function renamer(pane?: Pane | null, session?: Session | null) {
  session ??= pane && sessionByKey(pane.key);
  if (session) return (title: string) => run("rename_session", { session: refOf(session), title });
  if (!pane?.shell) return null;
  return (title: string) => {
    pane.name = title;
    pane.title.textContent = title;
    renderList();
    remember();
  };
}

/** Acts on a click after a moment, unless a second click makes it a double click. */
function clicks(node: HTMLElement, once: () => void, twice: () => void) {
  let timer = 0;
  node.addEventListener("click", (event) => {
    if (targetOf(event).closest("button, input") || Date.now() - carried < 300) return;
    clearTimeout(timer);
    if (event.detail < 2) timer = setTimeout(once, CLICK);
  });
  node.addEventListener("dblclick", (event) => {
    if (targetOf(event).closest("button, input")) return;
    clearTimeout(timer);
    twice();
  });
}

/** Whether a name is being typed in `part`, which drawing it again would throw away. */
const typingIn = (part: string) => Boolean($(part).querySelector("input.rename"));

/** Turns a title into a box for a new name, given to `apply`. Enter or leaving the box keeps it, Escape puts the old one back. */
function rename(node: HTMLElement, apply: ((title: string) => unknown) | null) {
  if (!apply || node.querySelector("input")) return;
  const old = node.textContent!;
  const input = el("input", { className: "rename", value: old, spellcheck: false });
  input.setAttribute("aria-label", "New name");
  node.replaceChildren(input);
  input.focus();
  input.select();
  let done = false;
  const finish = (keep: boolean) => {
    if (done) return;
    done = true;
    const title = input.value.trim();
    node.textContent = old;
    // What changed while the name was typed is drawn now.
    renderList();
    renderPanel();
    if (keep && title && title !== old) apply(title);
  };
  input.addEventListener("keydown", (event) => {
    event.stopPropagation();
    if (event.key === "Enter") finish(true);
    else if (event.key === "Escape") finish(false);
  });
  input.addEventListener("blur", () => finish(true));
  // The row or header around the box opens, drags or zooms on these.
  for (const type of ["click", "dblclick", "pointerdown"]) input.addEventListener(type, (event) => event.stopPropagation());
}

/** The chips naming the domains a session is assigned to, leaving one out. */
function chips(session: Session, except?: DomainId) {
  const names = session.domains.filter((id) => id !== except).map((id) => domainById(id)?.name);
  if (!names.length) return null;
  return el("div", { className: "chips" }, ...names.map((name) => el("span", { className: "chip plain", textContent: name })));
}

// The session list: the open sessions, then every domain as a folder holding
// its subdomains and then its own sessions, most recent first.

/** One row of the list, `depth` steps in. */
function node(className: string, depth: number, ...children: Child[]) {
  const row = el("li", { className: `node ${className}`, tabIndex: 0 }, ...children);
  row.style.setProperty("--depth", String(depth));
  return row;
}

/**
 * A row for a session, or for a shell, given as a stand-in with only a title
 * and a folder. `pane` is where it is open, if it is. Its one tool closes the
 * pane in the open list, and leaves `domain` in the tree.
 */
function sessionNode(session: Listed, pane: Pane | undefined, depth: number, domain?: DomainId) {
  // The agent's sign, with a running session's state in its corner.
  const dot = el("span", { className: "dot idle" });
  pane?.dots.push(dot);
  const kind = el("span", { className: "kind" }, agentMark(session.agent, pane?.host), dot);
  const apply = renamer(pane, session.id ? session : undefined);
  const title = el("span", { className: "title", textContent: session.title });
  const meta = el("span", { className: "meta", textContent: session.updated ? ago(session.updated) : "" });
  const tools = el("span", { className: "tools" });
  // In the tree, an empty place where a domain's arrow would be keeps it in line with its sibling domains.
  const slot = domain === undefined ? null : el("span", { className: "mark" });
  const row = node("leaf", depth, slot, kind, title, meta, tools);
  row.title = [session.title, sourceOf(session.agent, pane?.host ?? session.host, session.folder), apply && "Double-click to rename"].filter(Boolean).join("\n");
  // A row of the open list always has its pane, and a row of the tree a session its agent lists.
  const listed = session as Session;
  if (domain === undefined) tools.append(button("close", icon("close"), "Stop and close", () => stopPane(pane!)));
  else tools.append(button("close", icon("close"), "Remove from this domain", () => run("unassign", { domain, session: refOf(listed) })));
  row.classList.toggle("current", Boolean(pane) && state.view === "shell" && shown.includes(pane!));
  const open = () => (pane ? showPane(pane) : openSession(listed));
  clicks(row, open, () => rename(title, apply));
  carriable(row, () => (pane ? { pane, session: sessionByKey(pane.key) } : { session: listed }));
  row.addEventListener("keydown", (event) => event.target === row && event.key === "Enter" && open());
  return row;
}

/** How the domains nest, and each one's own sessions, most recent first. */
function treeOf() {
  const { domains, links, sessions } = state.snapshot;
  const byName = (a: Domain, b: Domain) => a.name.localeCompare(b.name);
  const kids = new Map<DomainId, Domain[]>(domains.map((domain) => [domain.id, []]));
  const below = new Set<DomainId>();
  for (const [parent, child] of links) {
    kids.get(parent)?.push(domainById(child)!);
    below.add(child);
  }
  for (const list of kids.values()) list.sort(byName);
  const own = new Map<DomainId, Session[]>(domains.map((domain) => [domain.id, []]));
  for (const session of sessions) for (const id of session.domains) own.get(id)?.push(session);
  for (const list of own.values()) list.sort((a, b) => b.updated - a.updated);
  return { roots: domains.filter((domain) => !below.has(domain.id)).sort(byName), kids, own };
}

/** The path of every domain that holds something to unfold. */
function foldable({ roots, kids, own } = treeOf()) {
  const paths: string[] = [];
  const walk = (domain: Domain, path: string) => {
    if (kids.get(domain.id)!.length || own.get(domain.id)!.length) paths.push(path);
    for (const child of kids.get(domain.id)!) walk(child, `${path}/${child.id}`);
  };
  for (const root of roots) walk(root, `${root.id}`);
  return paths;
}

const revealing = new Set<string>(); // Paths of the domains just unfolded, whose rows slide out once.

/** Unfolds or folds the domains at `paths`, and keeps the choice for the next run. */
function unfold(paths: string[], open: boolean) {
  for (const path of paths) open ? state.unfolded.add(path) : state.unfolded.delete(path);
  keep("tree", JSON.stringify([...state.unfolded]));
  if (open) for (const path of paths) revealing.add(path);
  renderList();
}

/** The rows for a domain and, while it is unfolded, for what it holds. A search unfolds every domain and keeps what matches. */
function domainRows(tree: ReturnType<typeof treeOf>, domain: Domain, depth: number, path: string): HTMLElement[] {
  const kids = tree.kids.get(domain.id)!;
  const own = tree.own.get(domain.id)!;
  const searching = Boolean(state.query.trim());
  const inner = kids.flatMap((child) => domainRows(tree, child, depth + 1, `${path}/${child.id}`));
  const sessions = own.filter((session) => matches(session, state.query));
  const named = domain.name.toLowerCase().includes(state.query.trim().toLowerCase());
  if (searching && !named && !inner.length && !sessions.length) return [];

  const holds = kids.length + own.length > 0;
  const open = searching || state.unfolded.has(path);
  const mark = el("span", { className: "mark" }, holds ? icon("fold") : null);
  const kind = el("span", { className: "kind" }, icon(open && holds ? "folderOpen" : "folder"));
  const title = el("span", { className: "title", textContent: domain.name });
  const count = domain.sessions.length;
  const meta = el("span", { className: "meta", textContent: count ? String(count) : "" });
  const tools = el(
    "span",
    { className: "tools" },
    button("", icon("locate"), "Show on the map", () => {
      show("map");
      focus(domain.id);
    }),
    button("", icon("add"), "New session here", () => openStarter(row, domain.id)),
  );
  const row = node(`domain${open ? "" : " folded"}${count ? "" : " empty"}`, depth, mark, kind, title, meta, tools);
  Object.assign(row.dataset, { domain: domain.id, path });
  row.setAttribute("role", "treeitem");
  if (holds) row.setAttribute("aria-expanded", String(open));
  row.title = `${domain.name}\nDouble-click to rename`;
  row.classList.toggle("current", state.view === "map" && state.focus === domain.id);
  const toggle = () => holds && !searching && unfold([path], !open);
  row.addEventListener("click", (event) => event.detail < 2 && !targetOf(event).closest("button, input") && toggle());
  row.addEventListener("dblclick", (event) => {
    if (targetOf(event).closest("button, input")) return;
    // The first click folded or unfolded the domain and drew the tree again,
    // so the fold goes back and the name is typed in the row now drawn.
    if (holds && !searching) unfold([path], !state.unfolded.has(path));
    const now = $("tree").querySelector<HTMLElement>(`[data-path="${path}"] .title`) ?? title;
    rename(now, (name) => run("rename_domain", { domain: domain.id, name }));
  });
  row.addEventListener("keydown", (event) => {
    if (event.target !== row) return;
    if (event.key === "Enter" || (event.key === "ArrowRight" && !open) || (event.key === "ArrowLeft" && open)) toggle();
  });
  if (!open) return [row];

  const all = searching || state.more.has(path) || sessions.length <= SHOWN + 1;
  const leaves = (all ? sessions : sessions.slice(0, SHOWN)).flatMap((session) => {
    const pane = panes.find((item) => item.key === keyOf(session));
    const row = sessionNode(session, pane, depth + 1, domain.id);
    const hit = hitOf(session, state.query);
    if (!hit) return row;
    // What was said goes on a row of its own beneath, which opens the session too.
    const line = node("quote", depth + 1, saidLine(hit, 8));
    line.tabIndex = -1;
    line.addEventListener("click", () => row.click());
    return [row, line];
  });
  if (!all) {
    const more = node("more", depth + 1, el("span", { className: "mark" }), el("span", { className: "kind" }), el("span", { className: "title", textContent: `${sessions.length - SHOWN} more` }));
    const showAll = () => {
      state.more.add(path);
      renderList();
    };
    more.addEventListener("click", showAll);
    more.addEventListener("keydown", (event) => event.key === "Enter" && showAll());
    leaves.push(more);
  }
  if (revealing.has(path)) for (const shown of [...inner, ...leaves]) shown.classList.add("enter");
  return [row, ...inner, ...leaves];
}

function renderList() {
  if (typingIn("list")) return;
  const { domains } = state.snapshot;
  for (const pane of panes) pane.dots = [];
  const open = panes.flatMap((pane) => {
    const session: Listed = sessionByKey(pane.key) ?? { title: paneName(pane), folder: pane.folder, domains: [] };
    return matches(session, state.query) ? [sessionNode(session, pane, 0)] : [];
  });
  const tree = treeOf();
  const rows = tree.roots.flatMap((root) => domainRows(tree, root, 0, `${root.id}`));
  const hosts = drawHosts(state.snapshot.hosts ?? [], state.query);

  // Drawing the tree again replaces the row the keyboard was on, so the keyboard moves to the row drawn in its place.
  const held = document.activeElement?.closest?.<HTMLElement>("#tree .node")?.dataset.path;
  $("open-list").replaceChildren(...open);
  $("tree").replaceChildren(...rows);
  revealing.clear();
  if (held) $("tree").querySelector<HTMLElement>(`[data-path="${held}"]`)?.focus();
  // A folded part keeps its heading, with how much it holds.
  for (const [section, list, count] of [["open", "open-list", open.length], ["hosts", "host-list", hosts], ["tree", "tree", domains.length]] as const) {
    const folded = state.folded.has(section);
    const head = document.querySelector(`[data-section="${section}"]`)!;
    $(list).hidden = folded;
    head.setAttribute("aria-expanded", String(!folded));
    head.parentElement!.classList.toggle("folded", folded);
    head.querySelector("small")!.textContent = folded && count ? String(count) : "";
  }
  $("open-head").hidden = !open.length;
  $("hosts-head").hidden = !hosts && !!state.query.trim();
  $("tree-head").hidden = !rows.length && !!state.query.trim();
  let note = "";
  if (!domains.length) note = "Double-click the map, or press +, to add a domain.";
  else if (!open.length && !rows.length && !hosts) note = "Nothing matches.";
  $("list-note").textContent = note;

  // The button unfolds every domain, or folds them all once every one is unfolded.
  const paths = foldable(tree);
  const every = paths.length > 0 && paths.every((path) => state.unfolded.has(path));
  const label = every ? "Fold every domain" : "Unfold every domain";
  $("fold-tree").replaceChildren(icon(every ? "foldAll" : "unfoldAll"));
  Object.assign($("fold-tree"), { title: label });
  $("fold-tree").setAttribute("aria-label", label);
  tick();
}

for (const head of document.querySelectorAll<HTMLElement>("#list h3 .fold")) {
  head.addEventListener("click", () => {
    const section = head.dataset.section!;
    if (!state.folded.delete(section)) state.folded.add(section);
    keep("sections", JSON.stringify([...state.folded]));
    renderList();
  });
}

// The list's parts: what is open, the hosts and the domains. A person puts
// them in the order they like, by dragging a heading or from its menu, and
// takes out a part they do not use.
const partNodes = Object.fromEntries(PARTS.map((part) => [part, document.querySelector<HTMLElement>(`#list-body [data-part="${part}"]`)!])) as Record<Part, HTMLElement>;
const partNode = (part: Part) => partNodes[part];

/** The parts as kept: in their order, a part this Deck added since at the end, and those taken out. */
function partsFrom(text: string | null) {
  const saved: { order?: unknown; hidden?: unknown } = JSON.parse(text ?? "{}") ?? {};
  const known = (list: unknown) => (Array.isArray(list) ? list.filter((item): item is Part => PARTS.includes(item)) : []);
  return { order: [...new Set([...known(saved.order), ...PARTS])], hidden: new Set(known(saved.hidden)) };
}

/** Puts the parts in their order, without those taken out, and says how many those are. A part that changes place glides there. */
function arrangeParts() {
  const nodes = state.parts.order.map(partNode);
  const before = nodes.map((node) => (node.hidden ? null : node.getBoundingClientRect().top));
  for (const [at, node] of nodes.entries()) {
    node.hidden = state.parts.hidden.has(state.parts.order[at]);
    $("parts-hidden").before(node);
  }
  $("parts-hidden").hidden = !state.parts.hidden.size;
  $("parts-hidden").textContent = `${state.parts.hidden.size} hidden`;
  if (matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  for (const [at, node] of nodes.entries()) {
    const moved = node.hidden || before[at] === null ? 0 : before[at] - node.getBoundingClientRect().top;
    if (moved) node.animate([{ transform: `translateY(${moved}px)` }, { transform: "none" }], { duration: 180, easing: "cubic-bezier(0.2, 0.8, 0.2, 1)" });
  }
}

/** Changes the parts' order or which are taken out, and keeps that for the next run. */
function setParts(change: (parts: typeof state.parts) => void) {
  change(state.parts);
  keep("parts", JSON.stringify({ order: state.parts.order, hidden: [...state.parts.hidden] }));
  arrangeParts();
}

/** Moves a part to stand before the part `before`, or last. */
function movePart(part: Part, before: Part | null) {
  setParts((parts) => {
    const order = parts.order.filter((item) => item !== part);
    order.splice(before ? order.indexOf(before) : order.length, 0, part);
    parts.order = order;
  });
}

/** The parts in sight, in their order: not taken out, and not empty of everything, as Open is with nothing open. */
const partsInSight = () => state.parts.order.filter((part) => partNode(part).offsetHeight > 0);

/** What can be done with the list's parts, as a menu: move the one under the pointer, take any out or bring it back, and put all as they were. */
function offerParts(anchor: HTMLElement, point?: { x: number; y: number }, part?: Part) {
  const seen = partsInSight();
  const at = part ? seen.indexOf(part) : -1;
  const up = at > 0 ? menuItem("Move up", () => movePart(part!, seen[at - 1])) : null;
  const down = at >= 0 && at < seen.length - 1 ? menuItem("Move down", () => movePart(part!, seen[at + 2] ?? null)) : null;
  const toggle = (item: Part) => setParts((parts) => void (parts.hidden.delete(item) || parts.hidden.add(item)));
  const changed = state.parts.hidden.size > 0 || state.parts.order.join() !== PARTS.join();
  const reset = () => setParts((parts) => Object.assign(parts, { order: [...PARTS], hidden: new Set<Part>() }));
  menu(
    anchor,
    [
      up,
      down,
      up || down ? menuRule() : null,
      ...state.parts.order.map((item) => menuItem(PART_NAMES[item], () => toggle(item), { on: !state.parts.hidden.has(item) })),
      changed ? menuRule() : null,
      changed ? menuItem("Reset", reset) : null,
    ],
    point,
  );
}

let dropping = false; // Whether a part was dropped just now, by a press that must not fold it too.
for (const part of PARTS) {
  const node = partNode(part);
  const head = node.querySelector("h3")!;
  head.addEventListener("contextmenu", (event) => {
    event.preventDefault();
    offerParts(head, { x: event.clientX, y: event.clientY }, part);
  });
  const more = head.querySelector<HTMLElement>(".more")!;
  more.addEventListener("click", () => offerParts(more, undefined, part));
  // A heading dragged up or down moves its part. A press that goes nowhere is a click, which folds it.
  head.addEventListener("pointerdown", (pressed) => {
    if (pressed.button !== 0 || targetOf(pressed).closest("button:not(.fold)")) return;
    const held = new AbortController();
    let lands: Part | null | undefined; // The part it would stand before, null for last, and undefined until it is dragged.
    const mark = (target?: Part | null) => {
      const last = partsInSight().filter((item) => item !== part).at(-1);
      for (const item of PARTS) {
        partNode(item).classList.toggle("before", item === target);
        partNode(item).classList.toggle("after", target === null && item === last);
      }
    };
    const move = (event: PointerEvent) => {
      if (lands === undefined && Math.abs(event.clientY - pressed.clientY) < 6) return;
      if (lands === undefined) {
        head.setPointerCapture(event.pointerId);
        node.classList.add("moving");
        document.body.classList.add("sorting");
      }
      // It lands before the first other part whose middle is below the pointer.
      const below = (item: Part) => event.clientY < (partNode(item).getBoundingClientRect().top + partNode(item).getBoundingClientRect().bottom) / 2;
      lands = partsInSight().find((item) => item !== part && below(item)) ?? null;
      mark(lands);
    };
    const stop = (event: PointerEvent) => {
      held.abort();
      node.classList.remove("moving");
      document.body.classList.remove("sorting");
      mark();
      if (lands === undefined) return;
      // The click of this press comes next, before anything waiting does.
      dropping = true;
      setTimeout(() => (dropping = false));
      if (event.type === "pointerup") movePart(part, lands);
    };
    for (const type of ["pointermove", "pointerup", "pointercancel"] as const) document.addEventListener(type, type === "pointermove" ? move : stop, { signal: held.signal });
  });
  // The click that ends a drag is not one on the heading.
  head.addEventListener("click", (event) => dropping && event.stopPropagation(), true);
}
$("parts-hidden").addEventListener("click", () => offerParts($("parts-hidden")));
$("list-body").addEventListener("contextmenu", (event) => {
  if (event.target !== $("list-body") && event.target !== $("list-note")) return;
  event.preventDefault();
  offerParts($("list-body"), { x: event.clientX, y: event.clientY });
});

$("list-body").addEventListener("scroll", () => $("list-body").classList.toggle("scrolled", $("list-body").scrollTop > 0), { passive: true });

$("fold-tree").addEventListener("click", () => {
  const paths = foldable();
  const every = paths.every((path) => state.unfolded.has(path));
  state.more.clear();
  unfold(every ? [...state.unfolded] : paths, !every);
});

$("add-root").addEventListener("click", () => {
  const box = $("add-root").getBoundingClientRect();
  const position = map.toWorld((freeLeft() + freeRight()) / 2, innerHeight / 2);
  openNamer(box.right + 8, box.top - 4, (text) => addDomain(text, { position }));
});

/** Whether a pane is where the person can see it. */
const seen = (pane: Pane) => state.view === "shell" && shown.includes(pane) && document.hasFocus();

/**
 * How an open pane is doing. A program that reports its state is taken at
 * its word: active while it works, blocked while it waits for the person,
 * and ready once it finished out of sight. Of one that reports nothing Deck
 * knows only its output: active while it prints, and ready when it fell
 * quiet after output nobody saw.
 */
function moodOf(pane: Pane, now: number) {
  if (pane.ended) return "ended";
  const said = pane.status.now?.state;
  if (said === "blocked") return "blocked";
  if (said) return said === "working" ? "active" : said !== "idle" && pane.fresh ? "ready" : "quiet";
  return now - pane.heard < timing.quiet ? "active" : pane.unseen ? "ready" : "quiet";
}

/** Marks each open session as active, blocked, ready, quiet or ended. */
function tick() {
  const now = Date.now();
  const moods = new Set();
  const live: DomainId[] = []; // Domains holding a session at work just now.
  for (const pane of panes) {
    if (seen(pane)) pane.unseen = pane.fresh = false;
    const mood = moodOf(pane, now);
    moods.add(mood);
    const waiting = mood === "blocked" ? waits(pane.status.now!) : "";
    for (const dot of pane.dots ?? []) {
      dot.className = `dot ${mood}`;
      dot.parentElement!.title = waiting;
    }
    // Its tab says the same, and what it is, under the pointer.
    pane.mood.className = `dot ${mood}`;
    const hint = [paneName(pane), waiting, sourceOf(pane.agent, pane.host, pane.folder), renamer(pane) && "Double-click to rename"].filter(Boolean).join("\n");
    if (hint !== pane.hint) pane.tab.title = pane.hint = hint;
    if (mood === "active") live.push(...(sessionByKey(pane.key)?.domains ?? []));
  }
  // The terminal's button says that a session waits, else that one finished out of sight.
  $("show-shell").classList.toggle("blocked", moods.has("blocked"));
  $("show-shell").classList.toggle("ready", moods.has("ready") && !moods.has("blocked"));
  map.light(live);
}

setInterval(tick, 1000);

// While sessions run, their agents name them and store new ones, so the list
// reads them again now and then, as it does whenever the window comes back.
setInterval(() => panes.some((pane) => pane.key) && document.hasFocus() && run("refresh"), REREAD);

$("list-search").addEventListener("input", () => {
  state.query = $("list-search").value;
  renderList();
  seek(state.query, renderList);
});
$("list-search").addEventListener("focus", beginSearch);

$("toggle-list").addEventListener("click", () => showList(!state.listed));
$("new-session").addEventListener("click", () => openStarter($("new-session")));
$("new-shell").addEventListener("click", () => openShell());
$("connect-host").addEventListener("click", () => openConnect());

// The domain panel

function sessionRow(session: Session, domain: DomainId) {
  const title = el("div", { className: "title", textContent: session.title, title: `${session.title}\nDouble-click to rename` });
  const tools = el("div", { className: "tools" }, button("open", "Open", "Open in a terminal", () => openSession(session)));
  if (session.domains.includes(domain)) tools.append(removeButton(domain, session));
  const folder = el("div", { className: "folder", title: `${AGENTS[session.agent]} · ${session.folder ?? "No folder"}` }, agentMark(session.agent), session.folder ?? "No folder");
  const when = el("div", { className: "when", textContent: ago(session.updated) });
  const row: Row = el("li", { className: "session" }, title, tools, folder, when, chips(session, domain));
  row.addEventListener("dblclick", (event) => !targetOf(event).closest("button, input") && rename(title, renamer(null, session)));
  carriable(row, () => ({ session, assignOnly: true }));
  row.mark = () => (when.textContent = ago(session.updated));
  return row;
}

function removeButton(domain: DomainId, session: SessionKey) {
  return button("remove", "×", "Remove from this domain", () => run("unassign", { domain, session: refOf(session) }));
}

function linkRow(label: string, domains: Domain[], unlink: (id: DomainId) => unknown) {
  const chips = domains.map((domain) => {
    const go = button("go", domain.name, `Go to ${domain.name}`, () => focus(domain.id));
    const drop = button("drop", "×", `Unlink ${domain.name}`, () => unlink(domain.id));
    return el("span", { className: "chip" }, go, drop);
  });
  return el("div", { className: "link-row" }, label, ...chips);
}

function renderPanel() {
  if (typingIn("panel")) return;
  const domain = domainById(state.focus);
  $("panel").hidden = !domain || state.view !== "map";
  document.body.classList.toggle("focused", !$("panel").hidden);
  if (!domain) return;
  const { links, sessions, missing } = state.snapshot;
  if (document.activeElement !== $("domain-name")) $("domain-name").value = domain.name;
  $("delete-domain").textContent = "Delete";
  $("nested").checked = state.nested;

  const parents = links.filter(([, child]) => child === domain.id).map(([id]) => domainById(id)!);
  const children = links.filter(([id]) => id === domain.id).map(([, id]) => domainById(id)!);
  const rows = [];
  if (parents.length) {
    rows.push(linkRow("Parents", parents, (id) => run("unlink", { parent: id, child: domain.id })));
  }
  if (children.length) {
    rows.push(linkRow("Subdomains", children, (id) => run("unlink", { parent: domain.id, child: id })));
  }
  $("domain-links").replaceChildren(...rows);

  const all = new Set(domain.sessions.map(keyOf));
  const here = (session: Session | MissingSession) => session.domains.includes(domain.id);
  const shown = state.nested ? (session: Session | MissingSession) => all.has(keyOf(session)) : here;
  const count = sessions.filter(here).length + missing.filter(here).length;
  $("domain-meta").textContent =
    domain.sessions.length === count
      ? `${count} ${count === 1 ? "session" : "sessions"}`
      : `${count} here, ${domain.sessions.length} with subdomains`;
  const gone = (session: MissingSession) => {
    const text = `Missing session ${session.id.slice(0, 8)}`;
    const tools = here(session) && el("div", { className: "tools" }, removeButton(domain.id, session));
    return el("li", { className: "session missing" }, el("div", { className: "title", textContent: text }), tools);
  };
  fillRows($("domain-sessions"), [
    ...sessions.filter(shown).map((session): Wanted => [shownOf(session, domain.id), () => sessionRow(session, domain.id)]),
    ...missing.filter(shown).map((session): Wanted => [shownOf(session, domain.id, "missing"), () => gone(session)]),
  ]);
}

$("domain-name").addEventListener("change", async () => {
  const renamed = await run("rename_domain", { domain: state.focus, name: $("domain-name").value });
  if (!renamed) $("domain-name").value = domainById(state.focus)?.name ?? "";
});

$("domain-name").addEventListener("keydown", (event) => {
  if (event.key === "Escape") {
    // Escape puts the name back, and only a second one closes the panel.
    event.stopPropagation();
    $("domain-name").value = domainById(state.focus)?.name ?? "";
  }
  if (event.key === "Enter" || event.key === "Escape") $("domain-name").blur();
});

$("close-panel").addEventListener("click", () => focus(null));
$("start-here").addEventListener("click", () => openStarter($("start-here"), state.focus));
$("add-existing").addEventListener("click", openPicker);

$("add-subdomain").addEventListener("click", () => {
  const box = $("add-subdomain").getBoundingClientRect();
  const parent = state.focus;
  openNamer(box.left, box.top - 44, (text) => addDomain(text, { parent }));
});

$("delete-domain").addEventListener("click", (event) => {
  if (event.detail > 1) return;
  if ($("delete-domain").textContent === "Delete") $("delete-domain").textContent = "Confirm delete";
  else run("delete_domain", { domain: state.focus });
});

$("nested").addEventListener("change", () => {
  state.nested = $("nested").checked;
  renderPanel();
});

// Starting a session: choose an agent, a domain and a folder

const starting = { anchor: null as HTMLElement | null, agent: "claude" as Agent, folder: "~" }; // What the starter opened from, the agent chosen in it, and the folder it offers on this machine.

/**
 * Fits the starter to the machine chosen in it. On a host only Claude Code
 * can be started, as Deck can follow only a session whose ID it chose, and
 * the folder is one there: the one kept for the host, or its home.
 */
function fitStarter() {
  const host = listedHosts().find((item) => item.name === $("starter-host").value);
  if (host) starting.agent = "claude";
  agentChoice($("starter-agent"), starting.agent, (agent) => (starting.agent = agent!), undefined, host ? "claude" : undefined);
  $("starter-folder").value = host ? (host.folder ?? "~") : starting.folder;
  $("starter-folder").placeholder = host ? `Folder on ${host.name}, such as ~/project` : "Folder, such as ~/project";
  // The folders offered are this machine's.
  host ? $("starter-folder").removeAttribute("list") : $("starter-folder").setAttribute("list", "folders");
}
$("starter-host").addEventListener("change", fitStarter);

function openStarter(anchor: HTMLElement, domain?: DomainId | null) {
  if (!$("starter").hidden && starting.anchor === anchor) return closeStarter();
  const { domains, sessions, last_folder: last } = state.snapshot;
  if (!domains.length) return toast("Add a domain first: double-click the map.");
  starting.anchor = anchor;
  const byName = [...domains].sort((a, b) => a.name.localeCompare(b.name));
  $("starter-domain").replaceChildren(...byName.map(({ id, name }) => el("option", { value: String(id), textContent: name })));
  const current = sessionByKey(active?.key)?.domains[0];
  $("starter-domain").value = String(domain ?? state.focus ?? current ?? byName[0].id);
  const folders = [...new Set(sessions.map((session) => session.folder).filter(Boolean))] as string[];
  $("folders").replaceChildren(...folders.map((value) => el("option", { value })));
  starting.folder = last ?? folders[0] ?? "~";
  $("starter-name").value = "";
  starting.agent = state.snapshot.last_agent ?? "claude";
  // Where it runs: this machine, or a host, as the active pane is on one.
  const hosts = listedHosts();
  $("starter-host").replaceChildren(el("option", { value: "", textContent: "This Mac" }), ...hosts.map(({ name }) => el("option", { value: name, textContent: `On ${name}` })));
  $("starter-host").value = hosts.some((host) => host.name === active?.host) && state.view === "shell" ? active!.host! : "";
  $("starter-host").hidden = !hosts.length;
  fitStarter();

  const box = anchor.getBoundingClientRect();
  $("starter").hidden = false;
  const { offsetWidth: wide, offsetHeight: tall } = $("starter");
  $("starter").style.left = `${Math.max(8, Math.min(box.left, innerWidth - wide - 8))}px`;
  $("starter").style.top = `${Math.max(8, Math.min(box.bottom + 6, innerHeight - tall - 8))}px`;
  $("starter-name").focus();
}

function closeStarter() {
  $("starter").hidden = true;
}

$("starter").addEventListener("submit", (event) => {
  event.preventDefault();
  const folder = $("starter-folder").value.trim();
  if (!folder) return toast("Enter a folder for the session.");
  closeStarter();
  startSession(Number($("starter-domain").value), folder, $("starter-name").value.trim() || null, starting.agent, $("starter-host").value || undefined);
});

document.addEventListener("pointerdown", (event) => {
  if (!targetOf(event).closest("#starter") && !starting.anchor?.contains(targetOf(event))) closeStarter();
});

$("show-settings").addEventListener("click", () => openSettings());
$("show-profile").addEventListener("click", () => openSettings("profile"));

// Adding sessions from the agent's history to the focused domain

function openPicker() {
  state.picked.clear();
  $("picker-search").value = "";
  state.pickAgent = null;
  agentChoice($("picker-agent"), null, (agent) => {
    state.pickAgent = agent;
    renderPicker();
  }, "All");
  $("picker").hidden = false;
  renderPicker();
  $("picker-search").focus();
}

function closePicker() {
  $("picker").hidden = true;
}

function renderPicker() {
  const domain = domainById(state.focus);
  if (!domain) return closePicker();
  $("picker-title").textContent = `Add sessions to ${domain.name}`;
  const rows = state.snapshot.sessions
    .filter((session) => !session.domains.includes(domain.id) && (!state.pickAgent || session.agent === state.pickAgent))
    .filter((session) => matches(session, $("picker-search").value))
    .map((session): [Session, Hit | undefined] => [session, hitOf(session, $("picker-search").value)])
    .map(([session, hit]): Wanted => [shownOf(session, hit), () => {
      const key = keyOf(session);
      const title = el("div", { className: "title", textContent: session.title, title: session.title });
      const when = el("div", { className: "when", textContent: ago(session.updated) });
      const folder = el("div", { className: "folder", title: AGENTS[session.agent] }, agentMark(session.agent), session.folder ?? "No folder");
      const row = el("li", { className: "session pick", tabIndex: 0 }, title, when, folder, hit && saidLine(hit), chips(session));
      row.setAttribute("role", "option");
      const mark = () => {
        when.textContent = ago(session.updated);
        row.classList.toggle("selected", state.picked.has(key));
        row.setAttribute("aria-selected", String(state.picked.has(key)));
      };
      const tick = () => {
        if (!state.picked.delete(key)) state.picked.add(key);
        mark();
        countPicked();
      };
      row.addEventListener("click", tick);
      row.addEventListener("keydown", (event) => {
        if (event.key !== " " && event.key !== "Enter") return;
        event.preventDefault();
        tick();
      });
      return Object.assign(row, { mark });
    }]);
  fillRows($("picker-list"), rows);
  $("picker-note").textContent = rows.length ? "" : "No session matches.";
  countPicked();
}

function countPicked() {
  $("picker-add").textContent = state.picked.size ? `Add ${state.picked.size}` : "Add";
  $("picker-add").disabled = !state.picked.size;
}

$("picker-search").addEventListener("input", () => {
  renderPicker();
  seek($("picker-search").value, renderPicker);
});
$("picker-search").addEventListener("focus", beginSearch);
$("picker-cancel").addEventListener("click", closePicker);
$("picker").addEventListener("pointerdown", (event) => event.target === $("picker") && closePicker());

$("picker").addEventListener("submit", async (event) => {
  event.preventDefault();
  const sessions = [...state.picked].map((key) => sessionByKey(key)).filter((session) => session !== undefined).map(refOf);
  if (await run("assign", { domain: state.focus, sessions })) closePicker();
});

// Naming a new domain

/** Adds one domain, or a folder's tree of domains when the text is a folder's path. */
async function addDomain(text: string, where: object) {
  if (!text.startsWith("/") && !text.startsWith("~")) return run("add_domain", { name: text, ...where });
  if (await run("import", { folder: text, ...where })) fit();
}

let whenNamed: ((name: string) => unknown) | null = null; // What the name box does with the name it is given.

function openNamer(x: number, y: number, onName: (name: string) => unknown) {
  whenNamed = onName;
  $("namer").style.left = `${Math.min(x, innerWidth - 312)}px`;
  $("namer").style.top = `${Math.min(y, innerHeight - 48)}px`;
  $("namer").hidden = false;
  $("namer-input").value = "";
  $("namer-input").focus();
}

function closeNamer() {
  $("namer").hidden = true;
  whenNamed = null;
}

$("namer").addEventListener("submit", (event) => {
  event.preventDefault();
  const [name, onName] = [$("namer-input").value.trim(), whenNamed];
  if (!name) return toast("Enter a name for the domain.");
  closeNamer();
  onName!(name);
});
$("namer-input").addEventListener("blur", closeNamer);

// The map: pan, zoom, move, focus and link

/** A press on the map: a pan, or with a domain under it, moving the domain or drawing a link from it. */
type Drag = ({ kind: "pan" } | { kind: "move" | "link"; domain: Domain; origin: { x: number; y: number } }) & { from: number[]; x: number; y: number; moved: boolean };
let drag: Drag | null = null;

$("map").addEventListener("pointerdown", (event) => {
  if (event.button !== 0) return;
  map.hold();
  const [x, y] = [event.clientX, event.clientY];
  const domain = domainById(map.domainAt(x, y));
  const press = { from: [x, y], x, y, moved: false };
  drag = domain ? { ...press, kind: event.shiftKey ? "link" : "move", domain, origin: { x: domain.x, y: domain.y } } : { ...press, kind: "pan" };
  $("map").setPointerCapture(event.pointerId);
});

$("map").addEventListener("pointermove", (event) => {
  const [x, y] = [event.clientX, event.clientY];
  if (!drag) {
    const hover = map.domainAt(x, y);
    $("map").classList.toggle("over", hover !== null);
    return map.mark({ hover });
  }
  const [dx, dy] = [x - drag.from[0], y - drag.from[1]];
  if (!drag.moved && Math.hypot(dx, dy) < 4) return;
  drag.moved = true;
  $("map").classList.add("dragging");
  if (drag.kind === "pan") {
    map.panBy(x - drag.x, y - drag.y);
  } else if (drag.kind === "move") {
    drag.domain.x = drag.origin.x + dx / map.view.k;
    drag.domain.y = drag.origin.y + dy / map.view.k;
    map.redraw();
  } else {
    map.mark({ rubber: { from: drag.domain.id, x, y }, drop: domainUnder(x, y) });
  }
  [drag.x, drag.y] = [x, y];
});

$("map").addEventListener("pointerup", async (event) => {
  const done = drag;
  drag = null;
  if (!done) return;
  $("map").classList.remove("dragging");
  map.mark({ rubber: null, drop: null });
  if (!done.moved) return focus(done.kind === "pan" ? null : done.domain.id);
  if (done.kind === "pan") {
    map.release();
  } else if (done.kind === "move") {
    const { id: domain, x, y } = done.domain;
    if (await run("move_domain", { domain, x, y })) return;
    Object.assign(done.domain, done.origin);
    map.redraw();
  } else {
    const child = domainUnder(event.clientX, event.clientY);
    if (child !== null && child !== done.domain.id) run("link", { parent: done.domain.id, child });
  }
});

$("map").addEventListener("pointerleave", () => map.mark({ hover: null }));

$("map").addEventListener("dblclick", (event) => {
  if (map.domainAt(event.clientX, event.clientY) !== null) return;
  const position = map.toWorld(event.clientX, event.clientY);
  openNamer(event.clientX, event.clientY, (text) => addDomain(text, { position }));
});

$("map").addEventListener(
  "wheel",
  (event) => {
    event.preventDefault();
    // A pinch arrives as a wheel with the control key down, in much finer steps.
    const rate = event.ctrlKey ? 0.012 : 0.0018;
    map.zoomAt(event.clientX, event.clientY, Math.exp(-event.deltaY * rate));
  },
  { passive: false },
);

// Arranging the whole map, for a view of every domain at once

/** Places every domain on rings, and offers to put them back. */
async function arrangeMap() {
  const before = state.snapshot.domains.map(({ id, x, y }) => [id, x, y]);
  if (!before.length || !(await run("arrange"))) return;
  glide(before);
  toast("Arranged every domain.", {
    label: "Undo",
    act: async () => {
      const after = state.snapshot.domains.map(({ id, x, y }) => [id, x, y]);
      if (await run("move_domains", { moves: before })) glide(after);
    },
  });
}

/** Shows every domain in its new place, and lets each drift there from where it was. */
function glide(from: number[][]) {
  fit();
  if (map.still) return;
  const domains = state.snapshot.domains;
  const start = new Map(from.map(([id, x, y]): [DomainId, number[]] => [id, [x, y]]));
  const end = new Map(domains.map(({ id, x, y }): [DomainId, number[]] => [id, [x, y]]));
  const began = performance.now();
  const step = (now: number) => {
    // A newer snapshot has taken over the drawing.
    if (state.snapshot.domains !== domains) return;
    const t = Math.min(1, (now - began) / 550);
    const eased = 1 - (1 - t) ** 3;
    for (const domain of domains) {
      const [[x0, y0], [x1, y1]] = [start.get(domain.id) ?? end.get(domain.id)!, end.get(domain.id)!];
      [domain.x, domain.y] = [x0 + (x1 - x0) * eased, y0 + (y1 - y0) * eased];
    }
    map.redraw();
    if (t < 1) requestAnimationFrame(step);
  };
  requestAnimationFrame(step);
}

$("arrange-map").addEventListener("click", arrangeMap);
$("fit-map").addEventListener("click", () => fit());

// Carrying a session or a pane: onto a domain to assign it, or into the
// terminal, where the spot it is dropped on says where it opens

let carry: { what: Carried; x: number; y: number; moved: boolean; drop: Drop | null } | null = null;
let carried = 0; // When the last carry ended, so the click that ends it opens nothing.
const EDGE = 0.28; // The share of a pane, from each edge, where a drop splits it.

/** Lets `node` be carried. `what` says what it carries: `{ session }`, `{ pane }`, and `assignOnly` for a domain's own list. */
function carriable(node: HTMLElement, what: () => Carried) {
  node.addEventListener("pointerdown", (event) => {
    // The empty part of a header along the top drags the window instead. As
    // in Tauri, only the element pressed itself counts, not those around it.
    if (event.button !== 0 || targetOf(event).closest("button, input") || targetOf(event).hasAttribute("data-tauri-drag-region")) return;
    carry = { what: what(), x: event.clientX, y: event.clientY, moved: false, drop: null };
  });
}

const inside = (box: Rect, x: number, y: number) => x >= box.left && x < box.right && y >= box.top && y < box.bottom;

/** Where a carry would land at a screen point, or null where it cannot. */
function dropAt(x: number, y: number): Drop | null {
  const { pane, session, assignOnly } = carry!.what;
  // A domain in the list takes a session in either view.
  const row = session && document.elementFromPoint(x, y)?.closest<HTMLElement>("#tree .node.domain");
  if (row) return { domain: Number(row.dataset.domain), row };
  // The monitor takes nothing dropped on it.
  if (state.view === "monitor") return null;
  if (state.view === "map") {
    const domain = session ? domainUnder(x, y) : null;
    if (domain !== null) return { domain };
    if (assignOnly || document.elementFromPoint(x, y) !== $("map")) return null;
    return { rect: { left: freeLeft(), top: 0, right: freeRight(), bottom: innerHeight } };
  }
  const box = $("shell").getBoundingClientRect();
  if (assignOnly || !inside(box, x, y)) return null;
  const group = groups(layout).find((item) => inside(item.box!.node.getBoundingClientRect(), x, y));
  if (!group) return { rect: box };
  // The group's other tabs say where it is, as the carried one leaves its place.
  const others = group.tabs.filter((item) => item !== pane);
  const target = others.includes(group.front) ? group.front : others[0];
  if (!target) return null;
  // On the strip, the tab goes between the two the pointer is nearest.
  const strip = group.box!.node.firstElementChild!.getBoundingClientRect();
  if (inside(strip, x, y)) {
    const middles = others.map((item) => item.tab.getBoundingClientRect()).map((tab) => (tab.left + tab.right) / 2);
    const at = middles.filter((middle) => middle < x).length;
    const edge = at < others.length ? others[at].tab.getBoundingClientRect().left : (others.at(-1)!.tab.getBoundingClientRect().right + 2);
    return { target, how: "tab", at, rect: { left: edge - 5, right: edge + 5, top: strip.top + 2, bottom: strip.bottom - 2 } };
  }
  const rect = group.front.node.getBoundingClientRect();
  const [across, down] = [(x - rect.left) / rect.width, (y - rect.top) / rect.height];
  const nearest = Object.entries({ left: across, right: 1 - across, top: down, bottom: 1 - down }).sort((p, q) => p[1] - q[1])[0];
  // The middle makes it a tab of the group, which it may already be.
  if (nearest[1] > EDGE) return others.length < group.tabs.length ? null : { target, how: "tab", rect };
  const side = nearest[0] as "left" | "right" | "top" | "bottom";
  const how = side === "left" || side === "right" ? "row" : "column";
  const before = side === "left" || side === "top";
  const half = {
    left: { ...rect.toJSON(), right: rect.left + rect.width / 2 },
    right: { ...rect.toJSON(), left: rect.left + rect.width / 2 },
    top: { ...rect.toJSON(), bottom: rect.top + rect.height / 2 },
    bottom: { ...rect.toJSON(), top: rect.top + rect.height / 2 },
  }[side];
  return { target, how, before, rect: half };
}

/** Outlines where a carry would land. */
function outline(drop: Drop | null) {
  const box = $("drop");
  const appearing = box.hidden;
  box.hidden = !drop?.rect;
  map.mark({ drop: drop?.domain ?? null });
  for (const row of document.querySelectorAll("#tree .target")) row.classList.toggle("target", row === drop?.row);
  drop?.row?.classList.add("target");
  if (!drop?.rect) return;
  // It glides between spots, but appears where it is.
  box.style.transition = appearing ? "none" : "";
  const { left, top, right, bottom } = drop.rect;
  Object.assign(box.style, { left: `${left + 4}px`, top: `${top + 4}px`, width: `${right - left - 8}px`, height: `${bottom - top - 8}px` });
}

document.addEventListener("pointermove", (event) => {
  if (!carry) return;
  if (!carry.moved) {
    if (Math.hypot(event.clientX - carry.x, event.clientY - carry.y) < 5) return;
    carry.moved = true;
    const { pane, session } = carry.what;
    $("ghost").textContent = pane ? paneName(pane) : session!.title;
    $("ghost").hidden = false;
    document.body.classList.add("carrying");
  }
  $("ghost").style.left = `${event.clientX + 12}px`;
  $("ghost").style.top = `${event.clientY + 12}px`;
  carry.drop = dropAt(event.clientX, event.clientY);
  outline(carry.drop);
});

document.addEventListener("pointerup", () => {
  const done = carry;
  carry = null;
  if (!done?.moved) return;
  carried = Date.now();
  $("ghost").hidden = true;
  document.body.classList.remove("carrying");
  outline(null);
  const { drop, what } = done;
  if (!drop) return;
  if (drop.domain !== undefined) return run("assign", { domain: drop.domain, sessions: [refOf(what.session!)] });
  const spot: Spot = drop.target ? { how: drop.how, before: drop.before, target: drop.target, at: drop.at } : "tab";
  const pane = what.pane ?? panes.find((item) => item.key === keyOf(what.session!));
  if (pane) showPane(pane, spot);
  else openSession(what.session!, spot);
});

// Terminals: each runs the agent's own interface for one session, or a shell

export const panes: Pane[] = []; // Every open pane, in the order opened.
const shown: Pane[] = []; // The panes on screen, each the front tab of its group, in reading order. Kept to match the layout.
let active: Pane | null = null; // The pane that last had the keyboard.
let layout: Tile | null = null; // How the open panes tile, in groups of tabs.
let built = ""; // The layout now on the page, as text, so an unchanged one is not built again.
let serials = 0; // Each pane's own number, which names it in that text.

/** The groups of the layout, in reading order. */
const groups = (node: Tile | null): Leaf[] => (!node ? [] : node.tabs ? [node] : node.items.flatMap(groups));

/** The group holding `pane`, with the split it sits in and its place there. */
function leafOf(pane: Pane | null, node: Tile | null = layout, parent: Split | null = null, index = 0): { leaf: Leaf; parent: Split | null; index: number } | null {
  if (!node || !pane) return null;
  if (node.tabs) return node.tabs.includes(pane) ? { leaf: node, parent, index } : null;
  for (const [at, item] of node.items.entries()) {
    const found = leafOf(pane, item, node, at);
    if (found) return found;
  }
  return null;
}

/** Makes a part of the layout hold what `now` does, in place, so the split around it need not know. */
function become(part: Tile, now: Tile) {
  for (const name of Object.keys(part)) delete (part as Record<string, unknown>)[name];
  Object.assign(part, now);
}

/**
 * Puts `pane` on screen: as a tab of `target`'s group, by default the active
 * pane's, after the tab in front or at place `at`; or in a group of its own
 * beside that group ("row") or below it ("column"), or `before` it, to the
 * left or above.
 */
function place(pane: Pane, how: Direction | "tab" = "tab", before = false, target: Pane | null = active, at?: number) {
  if (leafOf(pane)) return;
  const own: Leaf = { tabs: [pane], front: pane };
  const spot = leafOf(target) ?? leafOf(groups(layout)[0]?.front ?? null);
  if (!spot) {
    layout = own;
    return;
  }
  const { leaf, parent, index } = spot;
  if (how === "tab") {
    leaf.tabs.splice(at ?? leaf.tabs.indexOf(leaf.front) + 1, 0, pane);
    leaf.front = pane;
  } else if (parent?.dir === how) {
    const half = parent.sizes[index] / 2;
    parent.items.splice(before ? index : index + 1, 0, own);
    parent.sizes.splice(index, 1, half, half);
  } else {
    // The group becomes a split of itself and the new one.
    const old: Leaf = { tabs: leaf.tabs, front: leaf.front };
    become(leaf, { dir: how, items: before ? [own, old] : [old, own], sizes: [1, 1] });
  }
}

/**
 * Takes `pane` out of its group. The tab after it comes to the front, as in
 * a browser. A group left empty goes, and a split left with one part becomes
 * that part.
 */
function unplace(pane: Pane) {
  const found = leafOf(pane);
  if (!found) return;
  const { leaf, parent, index } = found;
  const at = leaf.tabs.indexOf(pane);
  leaf.tabs.splice(at, 1);
  if (leaf.tabs.length) {
    if (leaf.front === pane) leaf.front = leaf.tabs[Math.min(at, leaf.tabs.length - 1)];
    return;
  }
  if (!parent) {
    layout = null;
    return;
  }
  parent.items.splice(index, 1);
  parent.sizes.splice(index, 1);
  if (parent.items.length === 1) become(parent, parent.items[0]);
}

/** Builds the page for a part of the layout. */
function build(node: Tile): HTMLElement {
  if (node.tabs) return groupBox(node);
  const box = el("div", { className: `split ${node.dir}` });
  node.items.forEach((item, at) => {
    if (at) box.append(divider(node, at - 1));
    const part = build(item);
    part.style.flex = `${node.sizes[at]} 1 0`;
    box.append(part);
  });
  return box;
}

/**
 * The page for a group: a strip with its tabs, a button for one more, the
 * tools of the tab in front and the group's own, then its terminals, of
 * which the one in front shows.
 */
function groupBox(leaf: Leaf) {
  const act = (does: () => unknown) => () => {
    active = leaf.front;
    return does();
  };
  const add = button("add", icon("add"), "New shell", act(() => openShell()));
  add.dataset.action = "new_shell";
  const tabs = el("div", { className: "tabs" }, ...leaf.tabs.map((pane) => pane.tab));
  tabs.setAttribute("role", "tablist");
  // A wheel that turns down moves a full strip along, as in a browser.
  tabs.addEventListener("wheel", (event) => (tabs.scrollLeft += event.deltaX || event.deltaY), { passive: true });
  const gap = el("span", { className: "gap" });
  const slot = el("span", { className: "slot" });
  const right = button("", icon("right"), "Split right with a shell", act(() => split("row")));
  const down = button("", icon("down"), "Split down with a shell", act(() => split("column")));
  right.dataset.action = "split_right";
  down.dataset.action = "split_down";
  const strip = el("header", { className: "strip" }, tabs, add, gap, slot, el("i", { className: "rule" }), right, down);
  const node = el("div", { className: "group" }, strip, ...leaf.tabs.map((pane) => pane.node));
  leaf.box = { node, gap, slot };
  return node;
}

/** Brings a tab into sight in its row, which scrolls once it is full. */
function reveal(tab: HTMLElement) {
  const row = tab.parentElement;
  if (!row) return;
  const [at, within] = [tab.getBoundingClientRect(), row.getBoundingClientRect()];
  // Its start comes first: a tab wider than its row shows where its name begins.
  row.scrollLeft += at.left < within.left || at.width > within.width ? at.left - within.left : Math.max(0, at.right - within.right);
}

/** The edge between two parts of a split, which drags to share the room between them. */
function divider(node: Split, at: number) {
  const handle = el("div", { className: "divider", title: "Drag to resize" });
  handle.setAttribute("role", "separator");
  const beside = () => [handle.previousElementSibling, handle.nextElementSibling] as HTMLElement[];
  const share = (fraction: number) => {
    const total = node.sizes[at] + node.sizes[at + 1];
    node.sizes[at] = total * fraction;
    node.sizes[at + 1] = total * (1 - fraction);
    beside().forEach((part, side) => (part.style.flex = `${node.sizes[at + side]} 1 0`));
    rememberSoon();
  };
  dragging(handle, (event) => {
    const [before, after] = beside().map((part) => part.getBoundingClientRect());
    const row = node.dir === "row";
    const [start, end] = row ? [before.left, after.right] : [before.top, after.bottom];
    const fraction = ((row ? event.clientX : event.clientY) - start) / (end - start);
    share(Math.min(0.9, Math.max(0.1, fraction)));
  });
  handle.addEventListener("dblclick", () => share(0.5));
  return handle;
}

/**
 * The layout as text naming each group's tabs, which says whether the page
 * must be built again. Which tab is in front is not part of it: bringing
 * another forward only shows and hides.
 */
const shape = (node: Tile | null): string =>
  !node ? "" : node.tabs ? `[${node.tabs.map((pane) => pane.serial).join(" ")}]` : `${node.dir}(${node.items.map(shape).join(",")})`;

/** Puts the groups on screen as the layout tiles them, each showing the tab in front, and keeps the rest running behind it. */
function arrange() {
  // A pane in no group, as one a failed layout left out, becomes a tab of the first.
  for (const pane of panes) if (!leafOf(pane)) place(pane, "tab", false, groups(layout)[0]?.front ?? null);
  const all = groups(layout);
  shown.splice(0, shown.length, ...all.map((group) => group.front));
  const now = shape(layout);
  if (now !== built) {
    built = now;
    // The new groups take their tabs and terminals out of the old ones, which then go.
    const old = [...$("shell").querySelectorAll(":scope > .split, :scope > .group")];
    if (layout) {
      const root = build(layout);
      root.style.flex = "1 1 0";
      $("shell").append(root);
    }
    for (const box of old) box.remove();
  }
  for (const group of all) {
    group.box!.node.classList.toggle("active", group.tabs.includes(active!) && all.length > 1);
    if (group.box!.slot.firstChild !== group.front.tools) group.box!.slot.replaceChildren(group.front.tools);
    for (const pane of group.tabs) {
      const front = pane === group.front;
      pane.node.hidden = !front;
      pane.tab.classList.toggle("front", front);
      pane.tab.setAttribute("aria-selected", String(front));
    }
  }
  for (const pane of panes) {
    const kept = reopens(pane); // Its agent kept the other mode's colours, and can start again in its own for this one.
    pane.again.hidden = !pane.ended && !kept;
    pane.again.title = kept ? `Reopen in the agent's own ${look.mode} colours` : "Run again";
    pane.again.setAttribute("aria-label", pane.again.title);
    pane.locate.hidden = !sessionByKey(pane.key)?.domains.length;
  }
  $("shell-empty").hidden = shown.length > 0;
  if (state.view === "shell") {
    // The strips along the top stand in for a title bar: their empty part
    // drags the window, and the one at the left makes room for the window's
    // buttons while the list is hidden.
    const edge = $("shell").getBoundingClientRect();
    for (const { box, front } of all) {
      const at = box!.node.getBoundingClientRect();
      const top = at.top - edge.top < 2;
      box!.gap.toggleAttribute("data-tauri-drag-region", top);
      box!.node.classList.toggle("corner", top && at.left - edge.left < 2);
      reveal(front.tab);
    }
    for (const pane of shown) fitPane(pane);
    // The terminal takes the keys, unless they are being typed somewhere else.
    const elsewhere = document.activeElement?.matches("input, select") || ["settings", "picker", "starter", "namer", "connect"].some((id) => !$(id).hidden);
    if (!elsewhere) active?.term.focus();
  }
  renderList();
  remember();
}

/**
 * Copies a layout, turning each leaf into what `leaf` gives for it, or
 * leaving it out when that is null. A split left with one part becomes that
 * part. `leaf` answers undefined for a split, which is then copied part by part.
 */
function retile<Old, New>(node: Tiling<Old> | null | undefined, leaf: (node: Tiling<Old>) => New | null | undefined): Tiling<New> | null {
  if (node === null || node === undefined) return null;
  const own = leaf(node);
  if (own !== undefined) return own;
  const split = node as Exclude<Tiling<Old>, Old>;
  const parts = split.items.map((item, at) => [retile(item, leaf), split.sizes[at]] as const).filter((part): part is [Tiling<New>, number] => part[0] !== null);
  if (parts.length < 2) return parts[0]?.[0] ?? null;
  return { dir: split.dir, items: parts.map(([item]) => item), sizes: parts.map(([, size]) => size) };
}

let reopened = false; // Until the last run's panes are open again, the panes now open say nothing about them.
let remembered = ""; // The panes last kept for the next run, as the text sent.

/** Keeps the open panes and their layout in the store, so the next run opens them again. */
function remember() {
  if (!reopened) return;
  const kept = panes.filter((pane) => sessionByKey(pane.key) || pane.shell);
  const open = kept.map((pane) => {
    const session = sessionByKey(pane.key);
    const item = session ? { kind: "session", session: refOf(session) } : { kind: "shell", folder: pane.folder, name: pane.name ?? null, ...(pane.host && { host: pane.host }) };
    return { ...item, keeper: pane.keeper };
  });
  // A group keeps the tabs that can open again, and goes when none can.
  const save = (group: Leaf): Kept | null => {
    const tabs = group.tabs.filter((pane) => kept.includes(pane));
    const front = tabs.includes(group.front) ? group.front : tabs[0];
    return tabs.length ? { tabs: tabs.map((pane) => kept.indexOf(pane)), front: kept.indexOf(front) } : null;
  };
  const panesNow = { open, layout: retile<Leaf, Kept>(layout, (node: Tile) => node.tabs && save(node)) };
  const text = JSON.stringify(panesNow);
  if (text === remembered) return;
  remembered = text;
  run("keep_panes", { panes: panesNow });
}

/** Remembers once a drag has settled, and not on every step of it. */
let remembering = 0; // The remembering that waits for a drag to settle.

function rememberSoon() {
  clearTimeout(remembering);
  remembering = setTimeout(remember, 300);
}

/** Opens the panes that were open when Deck last stopped, tiled as they were, behind the map. */
export async function reopen() {
  const { open, layout: saved } = state.snapshot.panes;
  remembered = JSON.stringify(state.snapshot.panes);
  const opened = open.map((item) => {
    if (item.kind === "shell") {
      const host = item.host ?? undefined;
      const pane = Object.assign(addPane(item.name ?? host ?? "Shell", item.folder, null, undefined, host), { shell: true, name: item.name ?? undefined });
      return { pane, command: "shell", args: { folder: item.folder, keeper: item.keeper, host } };
    }
    const session = sessionByKey(keyOf(item.session));
    if (!session) return null;
    const pane = paneFor(session);
    // A session at work when Deck quit may still be: its keeper is found again.
    return { pane, command: "open", args: { session: refOf(session), keeper: item.keeper } };
  });
  // Turns the saved layout back into groups, leaving out the panes that could
  // not open. A pane alone, as Deck kept it before it had tabs, is a group of one.
  const restore = ({ tabs, front }: Kept): Leaf | null => {
    const found = tabs.flatMap((at) => opened[at]?.pane ?? []);
    return found.length ? { tabs: found, front: opened[front]?.pane ?? found[0] } : null;
  };
  layout = retile<Layout, Leaf>(saved, (node) => (typeof node === "number" ? restore({ tabs: [node], front: node }) : "tabs" in node ? restore(node) : undefined));
  active = groups(layout)[0]?.front ?? null;
  reopened = true;
  arrange();
  for (const { pane, command, args } of opened.filter((item) => item !== null)) {
    launch(pane, command, args).then((reply) => reply && follow(pane));
  }
}

/** The text a pane's terminal holds, for the self-test: the pane given, or one of those shown, by its place. */
export function screenText(of: Pane | number = 0) {
  const buffer = (typeof of === "number" ? shown[of] : of)?.term.buffer.active;
  if (!buffer) return "";
  const lines = Array.from({ length: buffer.length }, (_, row) => buffer.getLine(row)?.translateToString(true) ?? "");
  return lines.join("\n");
}

/**
 * Brings a pane to the front. A new one becomes a tab of the active pane's
 * group, or goes where `spot` says: "row" or "column" beside or below that
 * group, or `{ how, before, target, at }`, which also moves a pane that
 * already has a place.
 */
function showPane(pane: Pane, spot: Spot = "tab") {
  const { how, before = false, target = active, at }: Exclude<Spot, string> = typeof spot === "string" ? { how: spot } : spot;
  if (typeof spot !== "string" && target !== pane) unplace(pane);
  place(pane, how, before, target, at);
  leafOf(pane)!.leaf.front = pane;
  active = pane;
  show("shell");
  tick();
}

/** A new pane for a session, on its host if it has one. */
const paneFor = (session: Session) => addPane(session.title, session.folder, keyOf(session), undefined, session.host);

async function openSession(session: Session, spot: Spot = "tab") {
  const open = panes.find((pane) => pane.key === keyOf(session));
  if (open) return showPane(open, spot);
  const pane = paneFor(session);
  showPane(pane, spot); // A pane is measured only while it is on screen.
  if (await launch(pane, "open", { session: refOf(session) })) follow(pane);
}

/** Makes `pane` the one the keys go to, marked as such while more than one is on screen. */
function activate(pane: Pane) {
  const changed = active !== pane;
  active = pane;
  const all = groups(layout);
  for (const group of all) group.box?.node.classList.toggle("active", group.tabs.includes(pane) && all.length > 1);
  if (changed) followPane(pane);
  markSides();
}

/** Shows a section of the side panel for `pane`, or hides it when it already shows for that pane. */
function sideFor(pane: Pane, section: "changes" | "files") {
  const showing = sectionShown(section) && active === pane;
  activate(pane);
  if (showing) return showSection(section, false);
  followPane(pane);
  showSection(section, true);
}

/** Lights each pane's side buttons while their section shows for it. */
function markSides() {
  for (const pane of panes) for (const section of ["changes", "files"] as const) pane.sides[section].classList.toggle("on", sectionShown(section) && pane === active);
}
document.addEventListener("deck-side", markSides);

/**
 * Points the side panel at the folder `pane` works in: an agent's session
 * folder, with the session, or where a shell is now.
 */
async function followPane(pane: Pane) {
  const context = await contextOf(pane);
  if (context && active === pane) followContext(context);
}

/** What `pane` works in: an agent's session folder, with the session, or where a shell is now. */
async function contextOf(pane: Pane | null) {
  if (!pane || pane.host) return null;
  const session = sessionByKey(pane.key);
  if (session?.folder) return { root: session.folder, session: refOf(session) };
  if (pane.id === null) return null;
  const { folder } = await paneCall("folder", { pane: pane.id }).catch(() => ({ folder: undefined }));
  if (!folder) return null;
  // A shell's header names where it is now, as it changes folder.
  const shown = folder.replace(/^\/Users\/[^/]+/, "~");
  if (pane.shell && pane.sub.textContent !== shown) pane.sub.textContent = shown;
  return { root: folder, session: null };
}

/**
 * Gives the keys to the pane on screen `by` places after the active one, or
 * nearest it toward `by`, "left", "right", "up" or "down": of the panes on
 * that side and level with it, the closest, then the one sharing the most
 * edge. Out of the terminal, the terminal comes into view first.
 */
function goToPane(by: number | "left" | "right" | "up" | "down") {
  if (state.view !== "shell") return show("shell");
  if (!shown.length) return;
  let to: Pane | null = null;
  if (typeof by === "number") {
    const at = shown.findIndex((pane) => pane === active);
    to = at < 0 ? shown[0] : shown[(at + by + shown.length) % shown.length];
  } else if (active && shown.includes(active)) {
    const from = active.node.getBoundingClientRect();
    const across = by === "left" || by === "right";
    let best: { pane: Pane; gap: number; shared: number } | null = null;
    for (const pane of shown) {
      const box = pane.node.getBoundingClientRect();
      const gap = { left: from.left - box.right, right: box.left - from.right, up: from.top - box.bottom, down: box.top - from.bottom }[by];
      const shared = across
        ? Math.min(from.bottom, box.bottom) - Math.max(from.top, box.top)
        : Math.min(from.right, box.right) - Math.max(from.left, box.left);
      if (pane === active || gap < -1 || shared < 1) continue;
      if (!best || gap < best.gap - 1 || (gap <= best.gap + 1 && shared > best.shared)) best = { pane, gap, shared };
    }
    to = best?.pane ?? null;
  }
  if (!to) return;
  activate(to);
  to.term.focus();
}

/** Splits the active pane's group with a shell where that pane works now: to the right ("row") or below ("column"). */
function split(dir: Direction) {
  openShell(undefined, dir);
}

/**
 * Opens the user's own shell in a new tab, under `name` if given: in
 * `folder`, or else where the active pane works now, as a new tab in
 * Terminal starts where the last one is, or where the last session ran.
 * Beside a pane on a host it opens on that host, as it does given a `host`,
 * by a name Deck knows or an address.
 */
async function openShell(folder?: string | null, how: Direction | "tab" = "tab", name?: string, host = folder ? undefined : active?.host) {
  const beside = folder || host ? null : active?.id ?? null;
  // On a host, no folder asks for the one kept for it, or its home.
  folder ??= host ? "" : active?.folder ?? state.snapshot.last_folder ?? "~";
  const pane = Object.assign(addPane(name ?? host ?? "Shell", folder, null, undefined, host), { shell: true, name });
  showPane(pane, how);
  const reply = await launch(pane, "shell", { folder, beside, host });
  if (!reply) return;
  pane.folder = reply.folder ?? folder;
  pane.sub.textContent = whereOf(host, pane.folder);
  follow(pane);
}

/** Starts a new session with `agent` in a domain, under `name` if one is given, and opens it in a pane. */
async function startSession(domain: DomainId, folder: string, name: string | null, agent: Agent = "claude", host?: string) {
  const pane = addPane(name ?? "New session", folder, null, agent, host);
  showPane(pane);
  const reply = await launch(pane, "start", { domain, agent, folder, name, host });
  if (!reply) return;
  pane.key = keyOf(reply.session!);
  follow(pane);
  await run("snapshot");
  arrange();
}

/** Asks the core to run a process in a pane. Resolves to the reply, or to null when refused. */
async function launch(pane: Pane, command: string, args: object) {
  try {
    const { rows, cols } = pane.term;
    const light = look.mode === "light";
    const reply = await paneCall(command, { ...args, rows, cols, light });
    if (!panes.includes(pane)) {
      paneCall("close", { pane: reply.pane }).catch(() => {});
      return null;
    }
    Object.assign(pane, { id: reply.pane, keeper: reply.keeper ?? null, born: Date.now(), light: pane.host ? undefined : light });
    if (reply.note) toast(reply.note);
    // A keeper found again sends what it kept. The questions in it were
    // answered long ago, and the answers would now reach the program as typing.
    if (reply.data != null) {
      pane.replaying = true;
      pane.term.write(asDrawn(pane, reply.data), () => (pane.replaying = false));
    }
    rememberSoon();
    return reply;
  } catch (error) {
    toast((error as Error).message);
    closePane(pane);
    return null;
  }
}

function addPane(name: string, folder: string | null | undefined, key: string | null, agent = key?.split("/")[0] as Agent | undefined, host?: string) {
  const mark = agentMark(agent, host);
  mark.setAttribute("aria-label", AGENTS[agent!] ?? "Shell");
  const title = el("span", { className: "title", textContent: name });
  const sub = el("span", { className: "sub", textContent: whereOf(host, folder) });
  const body = el("div", { className: "term" });
  // Its parts are made one after another below, as each needs the pane to act on.
  const pane = { serial: ++serials, id: null, key, keeper: null, agent, folder, host, title, dots: [], ended: false, heard: Date.now(), sent: Promise.resolve(), wheel: 0 } as unknown as Pane;
  pane.status = new Status();
  pane.locate = button("", icon("locate"), "Show on the map", () => locate(pane));
  pane.again = button("", icon("again"), "Run again", () => restart(pane));
  pane.sides = {
    changes: button("side-tool", icon("changes"), "Changes", () => sideFor(pane, "changes")),
    files: button("side-tool", icon("folder"), "Files", () => sideFor(pane, "files")),
  };
  pane.sides.changes.dataset.action = "changes";
  pane.sides.files.dataset.action = "files";
  // The side panel shows this machine's files, and a host's are not on it.
  for (const side of Object.values(pane.sides)) side.hidden = Boolean(host);
  pane.sub = sub;
  pane.tools = el("span", { className: "tools" }, sub, pane.locate, pane.again, pane.sides.changes, pane.sides.files);
  // Its tab: the agent's sign with how it is doing in its corner, its name, and a button to close it.
  pane.mood = el("span", { className: "dot idle" });
  const close = button("close", icon("close"), "Stop and close", () => stopPane(pane));
  pane.tab = el("div", { className: "tab" }, el("span", { className: "kind" }, mark, pane.mood), title, close);
  pane.tab.setAttribute("role", "tab");
  // A press brings the tab forward at once, as in a browser, and may go on to
  // carry it. The click that ends it gives the keys back to the terminal.
  const onTab = (event: MouseEvent) => !targetOf(event).closest("button, input");
  pane.tab.addEventListener("pointerdown", (event) => event.button === 0 && onTab(event) && (active !== pane || !shown.includes(pane)) && showPane(pane));
  pane.tab.addEventListener("click", (event) => onTab(event) && pane.term.focus());
  pane.tab.addEventListener("auxclick", (event) => event.button === 1 && stopPane(pane));
  pane.tab.addEventListener("dblclick", (event) => onTab(event) && rename(title, renamer(pane)));
  carriable(pane.tab, () => ({ pane, session: sessionByKey(pane.key) }));
  pane.node = el("div", { className: "pane" }, body);
  $("shell").append(pane.node);

  // A mouse wheel glides through the scrollback; a trackpad already moves it smoothly.
  // Links a program marks, files among them, show as such; ⌘-click opens them, in `followLink`.
  const linkHandler = { activate() {}, allowNonHttpProtocols: true };
  // ⌥-drag selects text even while a program has the mouse, as in iTerm2.
  // Finding text marks its matches with decorations, which xterm.js counts as proposed.
  // A program that asks, as each agent does, is told of keys in full (the kitty
  // keyboard protocol), so ⇧⏎ or ⌃⏎ reach it as themselves, as in iTerm2.
  const options = { cursorBlink: true, scrollback: 5000, smoothScrollDuration: 120, macOptionClickForcesSelection: true, allowProposedApi: true, vtExtensions: { kittyKeyboard: true } };
  pane.term = new Terminal({ ...options, linkHandler, ...look.terminal });
  pane.fit = new FitAddon();
  pane.term.loadAddon(pane.fit);
  pane.search = new SearchAddon();
  pane.term.loadAddon(pane.search);
  // Characters take the room agents count for them: two cells for an emoji,
  // and no more for several signs that draw as one.
  pane.term.loadAddon(new UnicodeGraphemesAddon());
  pane.term.open(body);
  pane.find = findBar(pane);
  body.append(pane.find.node);
  // Drawing on the graphics card keeps a busy terminal smooth. Without it, or
  // when the card takes the context back, the terminal draws as plain elements.
  try {
    const drawer = new WebglAddon();
    drawer.onContextLoss(() => drawer.dispose());
    pane.term.loadAddon(drawer);
  } catch {
    // Plain elements it is.
  }
  const live = () => pane.id !== null && !pane.ended;

  pane.term.attachCustomKeyEventHandler((event) => !shortcut(event) && !macKey(pane, event) && !menuKey(pane, event));
  pane.term.attachCustomWheelEventHandler((event) => wheel(pane, event));
  catchLateText(pane.term);
  pane.term.registerLinkProvider({ provideLinks: (row, done) => textLinks(pane, row).then(done, () => done(undefined)) });
  body.addEventListener("mousedown", (event) => followLink(pane, event), true);
  pane.term.onData((data) => live() && type(pane, data));
  // A program can ask to hear when Deck turns light or dark, as Neovim does
  // (mode 2031), and ask which it is now (996). It then reads the colours
  // again, so a running editor follows a change of theme.
  pane.term.parser.registerCsiHandler({ prefix: "?", final: "h" }, (params) => {
    if (params.includes(2031)) pane.hears = true;
    return false;
  });
  pane.term.parser.registerCsiHandler({ prefix: "?", final: "l" }, (params) => {
    if (params.includes(2031)) pane.hears = false;
    return false;
  });
  // A program first asks whether the mode is known (DECRQM), and turns it on
  // only when it is. Characters are measured whole (2027) always: set for good.
  pane.term.parser.registerCsiHandler({ prefix: "?", intermediates: "$", final: "p" }, (params) => {
    const set = params[0] === 2031 ? (pane.hears ? 1 : 2) : params[0] === 2027 ? 3 : undefined;
    if (set === undefined) return false;
    if (live()) type(pane, `\x1b[?${params[0]};${set}$y`);
    return true;
  });
  // A program asks which terminal this is (XTVERSION), and what it can do
  // only of one that answers. Deck answers as itself, not as xterm.js: Claude
  // Code treats the wheel of a terminal so named as xterm.js reports it, and
  // a pane reports it line by line, as a native terminal does.
  pane.term.parser.registerCsiHandler({ prefix: ">", final: "q" }, (params) => {
    if (!params[0] && live()) type(pane, `\x1bP>|${terminalName}\x1b\\`);
    return true;
  });
  pane.term.parser.registerCsiHandler({ prefix: "?", final: "n" }, (params) => {
    if (params[0] !== 996) return false;
    if (live()) type(pane, scheme());
    return true;
  });
  // A program asks whether Deck reads what it is doing (OSC 7501), and says
  // so from then on. What it finished or asks for out of sight is news.
  pane.term.parser.registerOscHandler(7501, (body) => {
    if (body.trim() === "?") {
      if (live()) type(pane, KNOWN);
    } else if (pane.status.take(body)) {
      pane.fresh = ["done", "error"].includes(pane.status.now?.state ?? "") && !seen(pane);
      tick();
    }
    return true;
  });
  // What was under way is over once the shell prompts again (OSC 133 A), and a reset forgets everything.
  pane.term.parser.registerOscHandler(133, (body) => {
    if (body.startsWith("A")) pane.status.rest();
    return false;
  });
  pane.term.parser.registerEscHandler({ final: "c" }, () => {
    pane.status.clear();
    return false;
  });
  pane.term.onResize(({ rows, cols }) => live() && paneCall("resize", { pane: pane.id, rows, cols }).catch(() => {}));
  pane.watch = new ResizeObserver(() => {
    if (state.view !== "shell" || !shown.includes(pane)) return;
    reveal(pane.tab);
    fitPane(pane);
  });
  pane.watch.observe(body);
  pane.node.addEventListener("focusin", () => active !== pane && activate(pane));
  panes.push(pane);
  labelKeys();
  return pane;
}

/** Sends text to a pane's process as if typed. Keystrokes go one after another, so they arrive in the order typed. */
function type(pane: Pane, data: string) {
  if (pane.replaying) return;
  pane.sent = pane.sent.then(() => paneCall("write", { pane: pane.id, data })).catch(() => {});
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
function wheel(pane: Pane, event: WheelEvent) {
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
function catchLateText(term: Terminal) {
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

// Finding text in a pane

/**
 * The bar ⌘F opens over a pane, as in Terminal and iTerm2. It finds as you
 * type, ignoring case unless the text has a capital; ⏎ and ⌘G go to the next
 * match, with ⇧ to the one before, and ⎋ closes it.
 */
function findBar(pane: Pane) {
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

function openFind(pane: Pane) {
  pane.find.node.hidden = false;
  pane.find.input.focus();
  pane.find.input.select();
  if (pane.find.input.value) seekIn(pane, 1, true);
}

function closeFind(pane: Pane) {
  pane.find.node.hidden = true;
  pane.search.clearDecorations();
  pane.term.focus();
}

/** Goes to the next match, `by` 1, or the one before, -1. As one types, the match under way grows instead. */
function seekIn(pane: Pane, by: number, incremental = false) {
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
  const ground = look.terminal?.theme?.background;
  const accent = getComputedStyle(document.documentElement).getPropertyValue("--accent").trim();
  const solid = (colour?: string) => /^#[0-9a-f]{6}$/i.test(colour ?? "");
  const [from, to] = solid(ground) && solid(accent) ? [ground!, accent] : ["#000000", "#808080"];
  const channels = (colour: string) => [1, 3, 5].map((at) => parseInt(colour.slice(at, at + 2), 16));
  const [base, tint] = [channels(from), channels(to)];
  const mix = (share: number) => `#${base.map((value, at) => Math.round(value + (tint[at] - value) * share).toString(16).padStart(2, "0")).join("")}`;
  return { matchBackground: mix(0.22), matchOverviewRuler: to, activeMatchBackground: mix(0.45), activeMatchBorder: to, activeMatchColorOverviewRuler: to };
}

// Links in a pane's text that no program marked: web addresses, and paths,
// from the root, the home folder or here, with a slash, or a file's name with
// its kind, then maybe a line and a column. A path is a link only where the
// core finds a file or a folder.
const WEB_LINK = /\b(?:https?:\/\/|mailto:)[^\s<>"'`]+/g;
const PATH_LINK = /(?:~|\.{1,2})?\/[^\s<>"'`()[\]{}|]+|[\w@+-][\w.@+-]*\/[^\s<>"'`()[\]{}|]*|[\w@+-][\w.@+-]*\.[A-Za-z]\w{0,7}(?::\d+){0,2}/g;
const KEPT = 5000; // Milliseconds a pane remembers whether a path names something.

/** The links in the text around buffer row `row`, counted from 1, as xterm.js asks for them. */
async function textLinks(pane: Pane, row: number): Promise<ILink[]> {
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
async function located(pane: Pane, texts: string[]) {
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
function followLink(pane: Pane, event: MouseEvent) {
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
  else paneCall("follow", { pane: pane.id, link: link.text }).catch((error) => toast(error.message));
}

/**
 * The file or folder a link in `pane` names, with the line and column it
 * gives, as `src/main.rs:12:5`, or `file:///…#L12`. A web address or an app
 * names none.
 */
function fileOf(pane: Pane, text: string) {
  if (pane.host) return null; // Its files are not on this machine.
  const address = text.startsWith("file://");
  const path = address ? decodeURIComponent(text.replace(/^file:\/\/[^/]*/, "").split(/[?#]/)[0]) : pane.located?.get(text)?.path;
  if (!path || /\.app\/?$/.test(path)) return null;
  const [, line, column] = (address ? text.match(/#L(\d+)(?:C(\d+))?/) : text.match(/:(\d+)(?::(\d+))?$/)) ?? [];
  return { path, line: line ? Number(line) : null, column: column ? Number(column) : null };
}

const SPECIAL = /[\s!"#$&'()*;<=>?[\\\]^`{|}~]/g; // What a shell reads as more than itself.

/**
 * Pastes the paths of files dropped at `x`, `y` on a pane, as Terminal does:
 * a shell's special characters escaped, and a space after them. A paste of a
 * picture's path is how Claude Code takes a dropped picture. True when a pane
 * took them.
 */
export function dropFiles(paths: string[], x: number, y: number) {
  const pane = panes.find((item) => item.id !== null && item.node.contains(document.elementFromPoint(x, y)));
  if (!pane || !paths.length) return false;
  activate(pane);
  pane.term.focus();
  pane.term.paste(`${paths.map((path) => path.replace(SPECIAL, "\\$&")).join(" ")} `);
  return true;
}

// The window takes files dropped on it from Finder, and says where, in the
// screen's pixels, which the page's zoom scales as well.
tauri?.webview.getCurrentWebview().onDragDropEvent(({ payload }) => {
  if (payload.type === "drop") dropFiles(payload.paths, payload.position.x / devicePixelRatio, payload.position.y / devicePixelRatio);
});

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
const fullKeys = (pane: Pane) => Boolean(coreOf(pane.term).coreService.kittyKeyboard?.flags);

/** The keys that change what another means, in the order a key is written with them. */
const HELD = ["meta", "alt", "shift", "ctrl"] as const;

/** Types what a Mac terminal sends for `event`, if it is one of those keys. True when it was. */
function macKey(pane: Pane, event: KeyboardEvent) {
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
function menuKey(pane: Pane, event: KeyboardEvent) {
  if (!mac || !event.metaKey) return false;
  if (event.type === "keydown" && pressedKey(event) === "meta+KeyA") pane.term.selectAll();
  return true;
}

/** The modifiers held and the key's code, as `meta+KeyA`. */
const pressedKey = (event: KeyboardEvent) => [...HELD.filter((name) => event[`${name}Key`]), event.code].join("+");

// What a pane calls itself when a program asks, with the version once the desktop app has said it.
let terminalName = "NoemaDeck";
tauri?.app
  ?.getVersion()
  .then((version) => (terminalName = `NoemaDeck ${version}`))
  .catch(() => {});

/** The report that says whether Deck is dark (1) or light (2). */
const scheme = () => `\x1b[?997;${look.mode === "dark" ? 1 : 2}n`;

/** Copies the pane's output to its terminal until the process ends or the pane closes. */
async function follow(pane: Pane) {
  while (panes.includes(pane)) {
    let reply: PaneReply;
    try {
      reply = await paneCall("read", { pane: pane.id });
    } catch {
      return;
    }
    // Closing a pane ends its last read, which then has nothing to show.
    if (!panes.includes(pane)) return;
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
      pane.term.write("\r\n\x1b[2mEnded.\x1b[0m\r\n");
      return arrange();
    }
  }
}

/**
 * Fits a pane's terminal to its box, and keeps the reader on what they were
 * reading. At a new width xterm.js wraps the lines again, and that moves the
 * view: joined, the rows above the reader go, and it slides towards the foot.
 * So the reader is put back before the frame is shown. Then the program draws
 * again, an agent maybe everything it shows, which is kept off the screen
 * until it is done.
 */
function fitPane(pane: Pane) {
  const { term } = pane;
  const size = pane.fit.proposeDimensions();
  if (!size || isNaN(size.cols) || isNaN(size.rows) || (size.cols === term.cols && size.rows === term.rows)) return;
  const place = pane.held ? pane.held.place : placeOf(term);
  pane.fit.fit();
  goBack(term, place);
  pane.resized = Date.now();
  if (pane.id !== null && !pane.ended) holdRedraw(pane, place);
  else place?.mark?.dispose();
}

/** Keeps what a pane's program draws off the screen until it pauses, or for long enough. */
function holdRedraw(pane: Pane, place: Place) {
  pane.held ??= { place, top: 0, data: "", timer: 0, until: Date.now() + REDRAW.most };
  pane.held.top = pane.term.buffer.active.viewportY;
  waitRedraw(pane, REDRAW.start);
}

/** Shows what a pane holds after `wait` milliseconds more without output, or once it has held it long enough. */
function waitRedraw(pane: Pane, wait: number) {
  const held = pane.held;
  if (!held) return;
  clearTimeout(held.timer);
  held.timer = window.setTimeout(() => showRedraw(pane), Math.min(wait, held.until - Date.now()));
}

/** Shows what a pane's program drew while held, all at once, and the reader where they were. */
function showRedraw(pane: Pane) {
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
function placeOf(term: Terminal): Place {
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

const closed: Pick<Pane, "key" | "shell" | "folder" | "name" | "host">[] = []; // What the panes closed by hand ran, the last closed last, so they can open again.

/** Stops and closes `pane` at the person's word, and remembers what it ran. */
function stopPane(pane: Pane) {
  if (sessionByKey(pane.key) || pane.shell) closed.push({ key: pane.key, shell: pane.shell, folder: pane.folder, name: pane.name, host: pane.host });
  if (closed.length > 20) closed.shift();
  closePane(pane);
}

/** Opens the pane closed last again: its session, or a shell in its folder under its name. */
function reopenClosed(): unknown {
  const last = closed.pop();
  if (!last) return;
  if (last.shell) return openShell(last.folder, "tab", last.name, last.host);
  const session = sessionByKey(last.key);
  return session ? openSession(session) : reopenClosed();
}

/** Brings forward the tab `by` places after the one in front of the active group, round its ends. */
function goToTab(by: number) {
  const tabs = leafOf(active)?.leaf.tabs;
  if (!tabs) return panes.length ? showPane(panes[0]) : undefined;
  showPane(tabs[(tabs.indexOf(active!) + by + tabs.length) % tabs.length]);
}

/** Brings the next open session that waits for the person, else the next that finished out of sight. */
function goToWaiting() {
  const now = Date.now();
  const of = (mood: string) => panes.filter((pane) => moodOf(pane, now) === mood);
  const waiting = of("blocked").length ? of("blocked") : of("ready");
  if (!waiting.length) return toast("No session needs you.");
  showPane(waiting[(waiting.findIndex((pane) => pane === active) + 1) % waiting.length]);
}

function closePane(pane: Pane) {
  if (!panes.includes(pane)) return;
  if (pane.id !== null) {
    paneCall("close", { pane: pane.id })
      .catch(() => {})
      .then(() => run("snapshot"));
  }
  pane.watch.disconnect();
  pane.term.dispose();
  for (const part of [pane.node, pane.tab, pane.tools]) part.remove();
  panes.splice(panes.indexOf(pane), 1);
  // The tab that comes forward in its group takes the keys, and the map takes over when no pane is left.
  const group = leafOf(pane)?.leaf;
  unplace(pane);
  if (active === pane) active = (group?.tabs.length ? group.front : groups(layout)[0]?.front) ?? null;
  if (!panes.length && state.view === "shell") show("map");
  else arrange();
}

/** Runs a pane's session or shell again in a new pane that takes its place, on screen or off. */
async function restart(pane: Pane) {
  const session = sessionByKey(pane.key);
  if (!panes.includes(pane) || (!session && !pane.shell)) return;
  const fresh = Object.assign(addPane(paneName(pane), pane.folder, pane.key, pane.agent, pane.host), { shell: pane.shell, name: pane.name });
  fresh.sub.textContent = pane.sub.textContent; // Where a shell has moved to since it started.
  // The new pane takes the old one's tab place before the old one closes.
  const group = leafOf(pane)?.leaf;
  if (group) {
    group.tabs.splice(group.tabs.indexOf(pane), 0, fresh);
    if (group.front === pane) group.front = fresh;
  }
  if (active === pane) active = fresh;
  closePane(pane);
  const reply = session
    ? await launch(fresh, "open", { session: refOf(session) })
    : await launch(fresh, "shell", { folder: pane.folder, host: pane.host });
  if (reply) follow(fresh);
}

/** Agents that take a light or dark theme when they start, and keep it. */
const THEMED = new Set<Agent | undefined>(["claude", "antigravity"]);

/** Whether a pane's agent draws in the colours of the mode it started in, which Deck has since left. */
const foreign = (pane: Pane) => THEMED.has(pane.agent) && pane.light !== undefined && pane.light !== (look.mode === "light") && !pane.hears;

/**
 * Whether such a pane can start again on its session, to take its agent's own
 * colours for the mode. A session its agent has not stored yet could not be
 * found again.
 */
const reopens = (pane: Pane) =>
  foreign(pane) && !pane.ended && Boolean(sessionByKey(pane.key)) && !state.snapshot.waiting.some((session) => keyOf(session) === pane.key);

/**
 * How a pane's terminal is drawn. An agent that draws for the other mode
 * would write dark text on what is now a dark ground, or pale plates on it.
 * So its pane shows that mode's sixteen colours turned over, as the colours
 * the agent names in full are, and text still too faint is shifted until it
 * reads. A theme with one mode borrows the other's sixteen from the first theme.
 */
function dressOf(pane: Pane) {
  if (!foreign(pane)) return look.terminal;
  const mode = pane.light ? "light" : "dark";
  const own = look.theme?.terminal[mode] ?? [...themes.values()][0].terminal[mode] ?? {};
  return { ...look.terminal, theme: { ...look.terminal?.theme, ...turnedPalette(own) }, minimumContrastRatio: 4.5 };
}

/**
 * Dresses a pane's terminal for the look. An agent that keeps the other
 * mode's colours goes on working: what it has drawn is turned over, and
 * turned back once the look is its own again.
 */
function dress(pane: Pane) {
  Object.assign(pane.term.options, dressOf(pane));
  if (foreign(pane) === Boolean(pane.turned)) return;
  pane.turned = !pane.turned;
  turnCells(pane.term);
}

/** What reaches a pane's terminal of what its program wrote: as written, or with its colours turned over for the other mode. */
function asDrawn(pane: Pane, data: string) {
  const whole = (pane.cut ?? "") + data;
  const { text, rest } = pane.turned ? turnText(whole) : { text: whole, rest: "" };
  pane.cut = rest;
  return text;
}

function locate(pane: Pane) {
  const domain = sessionByKey(pane.key)?.domains[0];
  show("map");
  if (domain !== undefined) focus(domain);
}

// Keys

/** Draws the whole window larger or smaller, as Claude's desktop app does, and keeps the size. */
function zoomTo(level: number) {
  state.zoom = level;
  keep("zoom", level);
  // The window's buttons keep their size, so the page makes them more room, or less.
  document.body.style.setProperty("--zoom", String(level));
  fitWidths();
  return tauri!.webview.getCurrentWebview().setZoom(level);
}

/** What each shortcut does. `keys.ts` says which key each is on. */
const SHORTCUTS: Record<string, () => unknown> = {
  map: () => show("map"),
  shell: () => show("shell"),
  monitor: () => show("monitor"),
  fit: () => fit(),
  list: () => showList(!state.listed),
  new_session: () => openStarter($("new-session")),
  next_open: () => goToTab(1),
  previous_open: () => goToTab(-1),
  needs_you: () => goToWaiting(),
  new_shell: () => openShell(),
  connect: () => openConnect(),
  // A program on the alternate screen draws all of it, and keeps what it drew.
  clear: () => active?.term.buffer.active.type === "normal" && active.term.clear(),
  find: () => state.view === "shell" && active && openFind(active),
  // A sheet in front closes first; out of the terminal there is no pane to close.
  close_pane: () => closeFront() || (state.view === "shell" && active && stopPane(active)),
  reopen_pane: () => reopenClosed(),
  split_right: () => split("row"),
  split_down: () => split("column"),
  next_pane: () => goToPane(1),
  previous_pane: () => goToPane(-1),
  pane_left: () => goToPane("left"),
  pane_right: () => goToPane("right"),
  pane_up: () => goToPane("up"),
  pane_down: () => goToPane("down"),
  // A browser zooms its own page, so there it keeps these keys.
  ...(tauri && {
    zoom_in: () => zoomTo(ZOOMS[Math.min(ZOOMS.indexOf(state.zoom) + 1, ZOOMS.length - 1)]),
    zoom_out: () => zoomTo(ZOOMS[Math.max(ZOOMS.indexOf(state.zoom) - 1, 0)]),
    zoom_reset: () => zoomTo(1),
  }),
  files: () => toggleSection("files"),
  changes: () => toggleSection("changes"),
  side: () => toggleSide(),
  save: () => saveDoc(),
  go_to_file: () => {
    showSection("files", true);
    focusFilter();
  },
  settings: () => ($("settings").hidden ? openSettings() : closeSettings()),
  shortcuts: () => openSettings("shortcuts"),
  search: () => {
    showList(true);
    $("list-search").focus();
    $("list-search").select();
  },
};

/**
 * What a key press asks of Deck, if anything. A terminal lets these keys
 * through, and the side panel takes ⌘F and ⌘W for itself.
 */
function shortcut(event: KeyboardEvent) {
  const target = targetOf(event);
  const action = actionFor(event, Boolean(target?.closest?.(".pane")));
  const side = sideKey(target, action);
  return side === undefined ? (SHORTCUTS[action ?? ""] ?? null) : side;
}

document.addEventListener(
  "keydown",
  (event) => {
    const act = shortcut(event);
    if (!act) return;
    event.preventDefault();
    act();
  },
  true,
);

/** Closes the sheet or popup in front, if one is open. True when one was. */
function closeFront() {
  if (closeConnect()) return true;
  if (!$("settings").hidden) closeSettings();
  else if (!$("picker").hidden) closePicker();
  else if (!$("starter").hidden) closeStarter();
  else if (!$("namer").hidden) closeNamer();
  else return false;
  return true;
}

document.addEventListener("keydown", (event) => {
  if (event.key !== "Escape" || closeFront()) return;
  // Inside a terminal the key belongs to the agent, and in the editor to its own find bar.
  const on = document.activeElement as HTMLElement;
  if (on.closest(".pane") || inEditor(on)) return;
  if (on !== document.body) on.blur();
  else if (state.view === "map") focus(null);
});

$("show-map").addEventListener("click", () => show("map"));
$("show-shell").addEventListener("click", () => show("shell"));
$("show-monitor").addEventListener("click", () => show("monitor"));
window.addEventListener("focus", () => {
  run("refresh");
  tick();
});

// A browser tab can go away without closing its panes, so stop their processes.
window.addEventListener("pagehide", () => {
  if (tauri) return;
  for (const pane of panes) {
    if (pane.id === null) continue;
    const request = JSON.stringify({ command: "close", args: { pane: pane.id } });
    navigator.sendBeacon("/pane", new Blob([request], { type: "application/json" }));
  }
});

// Start

// The self-test and the screenshot script, which run from outside the page,
// reach it through this. Nothing of theirs loads until one of them asks.
window.deckTest = () => import("./selftest");

// The desktop window on macOS draws under its title bar, where the window's buttons sit.
document.body.classList.toggle("overlaid", Boolean(tauri) && navigator.userAgent.includes("Mac"));
// A new look repaints the map and restyles every terminal.
let shownMode: typeof look.mode = null; // Light or dark, as the terminals were last told.
watch(({ painter, mode }) => {
  map.paintWith(painter);
  for (const pane of panes) {
    dress(pane);
    // The graphics card keeps each glyph drawn in its colours, which a new
    // palette or contrast leaves stale until they are drawn again.
    pane.term.clearTextureAtlas();
    fitPane(pane);
    if (pane.hears && shownMode && mode !== shownMode && pane.id !== null && !pane.ended) type(pane, scheme());
  }
  shownMode = mode;
  restyleMonitor();
  // A pane whose agent kept the old colours gains its button to reopen it in its own, and one that is in step again loses it.
  arrange();
});
setupSettings({
  appearance: (appearance) => run("set_appearance", { appearance }),
  shortcuts: (shortcuts) => run("set_shortcuts", { shortcuts }),
  fonts: () => send("fonts", {}),
});
setupProfile((profile) => run("set_profile", { profile }));
setupUsage({
  usage: () => send("usage", {}),
  limits: (request) => send("limits", request),
  agents: AGENTS,
  agentMark,
  session: sessionByKey,
  open: (session) => {
    closeSettings();
    openSession(session);
  },
});
setupMonitor({
  sample: (host) => send("monitor", { host }),
  hosts: () => listedHosts().map((host) => host.name),
  // An open pane by the ID the core gave it, as the lists show it.
  pane: (id) => {
    const pane = panes.find((item) => item.id === id);
    return pane ? { id, name: paneName(pane), mark: () => agentMark(pane.agent, pane.host), show: () => showPane(pane) } : null;
  },
});
setupHosts({
  ask: (command, args) => send<HostsReply>("hosts", { command, args }),
  keep: (command, args) => run(command, args),
  connect: (host) => {
    closeSettings();
    return openShell(undefined, "tab", undefined, host);
  },
  monitor: (host) => {
    closeSettings();
    show("monitor");
    watchHost(host);
  },
  session: (host) => {
    closeSettings();
    openStarter($("new-session"));
    $("starter-host").value = host;
    fitStarter();
  },
  settings: () => openSettings("hosts"),
  inSettings: () => !$("settings").hidden,
  tell: toast,
  icon,
});
setupSide({
  files: (command, args) => send<FilesReply>("files", { command, args }),
  toast,
  icon: (name) => icon(name as keyof typeof ICONS),
  showTerminal: () => state.view !== "shell" && show("shell"),
  focusPane: () => active?.term.focus(),
  outside: (path) => send("files", { command: "outside", args: { path } }).catch((error) => toast(error.message)),
  context: () => contextOf(active),
  activePane: () => active?.serial ?? null,
});
const zoom = Number(kept("zoom"));
if (tauri && zoom !== 1 && ZOOMS.includes(zoom)) zoomTo(zoom);
setWidth("list", Number(kept("list-width")));
setWidth("panel", Number(kept("panel-width")));
showList(kept("list") !== "hidden");
try {
  state.unfolded = new Set(JSON.parse(kept("tree") ?? "[]"));
  state.folded = new Set(JSON.parse(kept("sections") ?? "[]"));
  state.parts = partsFrom(kept("parts"));
  arrangeParts();
} catch {
  // A list kept by an older run starts as it is.
}
labelKeys();
show("map");
restoreSide();
if ((await run("snapshot")) && map.fresh) fit();
await reopen();

// Files other programs ask the window to show: the Finder's Open With, and
// `noema-deck open` or a `noema-deck://` link elsewhere.
async function takeOpened() {
  const targets = await tauri!.core.invoke<Target[]>("opened");
  for (const target of targets) await openTarget(target.path, target.line, target.column, true);
}
if (tauri) {
  tauri.event.listen("opened", takeOpened);
  takeOpened();
}
