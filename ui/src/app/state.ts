// What the page holds while it runs, which its parts share: the snapshot on
// the page and what the person chose to see, the open panes and how they
// tile, the map, and the choices kept with the window's. A module cannot
// reassign another's bindings, so what several parts change is held on these
// objects, and what only one part changes stays in that part.

import type { FitAddon } from "@xterm/addon-fit";
import type { SearchAddon } from "@xterm/addon-search";
import type { WebglAddon } from "@xterm/addon-webgl";
import type { IMarker, Terminal } from "@xterm/xterm";
import type { Chat } from "../chat/chat";
import { MapView } from "../map/map";
import { $, kept } from "../shared/dom";
import type { Agent, ChatEvent, DomainId, PaneId, SessionKey, Snapshot } from "../shared/types";
import type { Status } from "../terminal/status";
import type { Tone } from "../terminal/turn";
import type { Tile } from "./tiling";

/** An open pane: a tab whose body runs an agent on a session, or a shell. */
export interface Pane {
  serial: number; // Its own number, which names it in the layout.
  id: PaneId | null; // The core's number for it, once its process runs.
  key: string | null; // Its session, or null for a shell and for a session not yet started.
  keeper: string | null; // The name of the process that holds its program, and may outlive Deck.
  agent: Agent | undefined;
  folder: string | null | undefined;
  shell?: boolean; // Whether it runs the login shell, which may run an agent typed at its prompt.
  name?: string; // What a shell was renamed to.
  host?: string; // The host it runs on, over SSH. This machine when none.
  away?: boolean; // Whether it runs in the background, with no tab.
  elsewhere?: boolean; // Whether another Deck runs it, so this one only shows it until that one lets go.
  node: HTMLElement; // Its body, which shows while its tab is in front.
  face: Face; // What fills its body.
  tab: HTMLElement; // Its tab in its group's strip.
  title: HTMLElement;
  mood: HTMLElement; // The mark on its tab that shows how it is doing.
  tools: HTMLElement; // Its own buttons, which its group's strip shows while it is in front.
  where?: string; // Where a shell is now, as it changes folder.
  again: HTMLElement;
  dots: HTMLElement[]; // Its marks in the lists, which show how it is doing.
  status: Status;
  born: number; // When its process started.
  heard: number; // When it last printed.
  ended: boolean;
  unseen?: boolean; // Whether it printed out of sight.
  fresh?: boolean; // Whether it finished out of sight.
  told?: string; // How it was marked last, so news of it is told once.
}

/**
 * What fills a pane's body: a terminal. Whatever the rest of the page asks of
 * a body it asks here, so a body of another kind can answer as well.
 */
export interface Face {
  focus(): void;
  /** Fits it to the room its pane has now. */
  fit(): void;
  /** Clears what it shows, where that is its own to clear. */
  clear(): void;
  /** Opens its bar for finding text. */
  find(): void;
  /** Takes the files dropped on it, by their paths. */
  drop(paths: string[]): void;
  /** Takes on the page's look. `turned` says the page has just gone from light to dark, or back. */
  restyle(turned: boolean): void;
  /** Whether it still shows in the colours of the mode the page has left. */
  foreign(): boolean;
  /** Lets go of what it holds, as its pane closes. */
  close(): void;
}

/** A pane whose body is a terminal, with what Deck keeps about that terminal. */
export interface TermPane extends Pane {
  body: HTMLElement; // Where its terminal is drawn.
  term: Terminal;
  fit: FitAddon;
  search: SearchAddon;
  find: { node: HTMLElement; input: HTMLInputElement; count: HTMLElement; colours?: string };
  watch: ResizeObserver;
  drawer?: WebglAddon | null; // What draws it on the graphics card while it has that, or null once the card took it back.
  replaying?: boolean; // Whether it is drawing what its keeper kept, whose questions are long answered.
  sent: Promise<unknown>; // The last keystroke on its way.
  wheel: number; // What is left of a line the wheel turned.
  hears?: boolean; // Whether its program asked to hear of light and dark.
  light?: boolean; // Whether it started in light mode.
  turned?: boolean; // Whether its colours are turned over for the other mode.
  tone?: Tone; // How the look softens its colours, if it does.
  cut?: string; // The start of a colour sequence its program has yet to finish.
  located?: Map<string, { path: string | null; at: number }>; // What the paths in its text name.
  held?: Held; // What its program drew since its size changed, kept off the screen.
  resized?: number; // When its size last changed.
  asked?: boolean; // Whether a process was asked for it.
  runs?: "terminal" | "chat"; // Which of the session's two programs its process is: the agent's own interface, or the agent as a chat.
  starting?: Promise<boolean>; // Its chat's agent on its way to running, so two things typed start one.
  faces?: HTMLElement; // The switch between its chat and its terminal, for a session that reads as a chat.
  chat?: Chat; // Its session as a chat, once that was asked for.
  reads?: boolean; // Whether the chat shows in place of the terminal.
  handing?: boolean; // Whether its terminal, turned to while the chat's agent worked, takes the session once that agent is done.
  early?: ChatEvent[]; // What its chat's agent told before the chat was there to take it.
  draft?: string; // What was typed in its chat when Deck last stopped.
  wanted?: Record<string, string>; // What a fork's agent is to run with: what the chat it came from ran with.
  begun?: object; // How its new session was started, which starts it again in the other face until the agent stores it.
  typed?: { agent: Agent; since: number; folder: string | null; known: Set<string> }; // The agent its shell runs, as typed there: since when, in which folder, and the sessions that agent had then.
  beneath?: { id: PaneId; keeper: string | null }; // Its shell, kept while its chat runs the session typed there.
}

/** Where a reader is in a pane's scrollback, from `placeOf`, or null at its foot. */
export type Place = {
  mark: IMarker | undefined; // On the line at the top of the view, which xterm.js moves as it wraps lines again.
  into: number; // How many rows of that line are above the view.
  words: string | null; // The start of the first row in view with words, for when the scrollback is cleared and the mark with it.
  offset: number; // How far into the view that row is.
  fromFoot: number; // How far the view is from the foot.
} | null;

/** What a pane's program drew since its size changed, and where the reader was then. */
type Held = { place: Place; top: number; data: string; timer: number; until: number };

/** The snapshot on the page. Until the core first answers, it holds only empty lists. */
type Drawn = Partial<Snapshot> & Pick<Snapshot, "domains" | "links" | "sessions" | "missing" | "waiting" | "panes" | "hosts" | "agents">;
export type View = "map" | "shell" | "monitor";
/** How a session opens: as a chat, or in a terminal. */
export type Opening = "chat" | "terminal";

// The narrowest, usual and widest a part beside the map can be dragged.
export const WIDTHS = { list: [200, 264, 520], panel: [260, 320, 560] };
export type Side = keyof typeof WIDTHS;

/** How long Deck waits on a pane, in milliseconds. The self-test shortens these and waits each one out. */
export const timing = {
  quiet: 3000, // Without output before an open session counts as quiet.
  linger: 2000, // A pane whose process ends sooner stays up, so what it printed can be read.
  settle: 5000, // A new pane spends drawing itself before its output counts as news.
};

/** The list's parts, in the order they come in until a person moves them. */
export const PARTS = ["open", "hosts", "tree"] as const;
export type Part = (typeof PARTS)[number];

export const map = new MapView($("map"));

const NOTHING: Drawn = { domains: [], links: [], sessions: [], missing: [], waiting: [], panes: { open: [], layout: null }, hosts: [], agents: [] };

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
  folded: new Set<string>(), // Parts of the list folded away: "open", "hosts", "tree".
  // The list's parts in the person's order, and those they took out.
  parts: { order: [...PARTS] as Part[], hidden: new Set<Part>() },
  active: null as Pane | null, // The pane that last had the keyboard.
  layout: null as Tile | null, // How the open panes tile, in groups of tabs.
};

export const panes: Pane[] = []; // Every open pane, in the order opened.
export const shown: Pane[] = []; // The panes on screen, each the front tab of its group, in reading order. Kept to match the layout.

/** Choices about how Deck behaves, kept with the window's, which Settings changes. */
export const choices = {
  opensAs: (kept("face") ?? "terminal") as Opening, // The face sessions open with, a choice about the layout kept with the window's.
  notifies: kept("notify") ?? "on", // Whether an agent that waits or finishes while Deck is away is told of.
  wakesOn: kept("wake") ?? "open", // Whether a chat starts its agent as it opens, or only once something is typed.
  firstAgent: kept("first-agent") ?? "last", // The agent New session offers first, or the one last used.
  chatSize: kept("chat-size") ?? "14", // The size of a chat's text, in pixels.
  chatWidth: kept("chat-width") ?? "880", // How wide a chat's transcript runs, in pixels.
  editorKeys: kept("editor-keys") ?? "standard", // Whether the side panel's editors take Vim's keys.
};

// How a session is known, and finding a domain or a session in the snapshot.
export const keyOf = (session: Partial<SessionKey>) => `${session.agent}/${session.id}`;
export const refOf = (session: SessionKey): SessionKey => ({ agent: session.agent, id: session.id });
export const domainById = (id: DomainId | null) => state.snapshot.domains.find((domain) => domain.id === id);
export const sessionByKey = (key?: string | null) => state.snapshot.sessions.find((session) => keyOf(session) === key);
