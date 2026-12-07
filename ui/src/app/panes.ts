// Panes: each runs the agent's own interface for one session, or a shell.
// Opening and showing them, which one has the keys, starting new sessions,
// and closing and restarting them.

import { FitAddon } from "@xterm/addon-fit";
import { SearchAddon } from "@xterm/addon-search";
import { UnicodeGraphemesAddon } from "@xterm/addon-unicode-graphemes";
import { Terminal } from "@xterm/xterm";
import { look } from "../settings/theme";
import { $, button, el, targetOf } from "../shared/dom";
import { label as labelKeys } from "../shared/keys";
import type { Agent, Direction, DomainId, Session, SessionKey } from "../shared/types";
import { followContext, sectionShown, showSection } from "../side/side";
import { KNOWN, Status } from "../terminal/status";
import { carriable } from "./carry";
import { listen, showChat } from "./chats";
import { asDrawn, dressOf, foreign, restyle, toneOf } from "./dress";
import { findBar, openFind } from "./find";
import { agentMark, AGENTS, icon } from "./icons";
import { followLink, pastePaths, textLinks } from "./links";
import { moodOf, seen, tick } from "./moods";
import { fitPane } from "./redraw";
import { paneCall } from "./requests";
import { rememberSoon } from "./restore";
import { rename } from "./rows";
import { chatFirst, paneName, readable, renamer, sessionMenu } from "./sessions";
import { shortcut } from "./shortcuts";
import { run } from "./snapshot";
import { keyOf, type Pane, panes, refOf, sessionByKey, shown, state, type TermPane } from "./state";
import { catchLateText, follow, macKey, menuKey, scheme, terminalName, type, wheel } from "./terminal";
import { arrange, groups, leafOf, markSides, place, reveal, unplace } from "./tiling";
import { complain, toast } from "./toast";
import { show } from "./views";

/**
 * Where a pane goes on screen: a tab in the active pane's group, a group of
 * its own beside or below it, or either by another pane, the tab at place `at`.
 */
export type Spot = Direction | "tab" | { how?: Direction | "tab"; before?: boolean; target?: Pane | null; at?: number };

let serials = 0; // Each pane's own number, which names it in the layout.

/**
 * Brings a pane to the front. A new one becomes a tab of the active pane's
 * group, or goes where `spot` says: "row" or "column" beside or below that
 * group, or `{ how, before, target, at }`, which also moves a pane that
 * already has a place.
 */
export function showPane(pane: Pane, spot: Spot = "tab") {
  // One in the background takes a tab again, and stops with Deck as any other.
  if (pane.away) {
    pane.away = false;
    paneCall("background", { pane: pane.id, on: false }).catch(() => {});
  }
  const { how, before = false, target = state.active, at }: Exclude<Spot, string> = typeof spot === "string" ? { how: spot } : spot;
  if (typeof spot !== "string" && target !== pane) unplace(pane);
  place(pane, how, before, target, at);
  leafOf(pane)!.leaf.front = pane;
  state.active = pane;
  show("shell");
  tick();
}

/** A new pane for a session, on its host if it has one. */
export const paneFor = (session: Session) => addPane(session.title, session.folder, keyOf(session), undefined, session.host);

/**
 * Opens a session in a tab, or brings its tab forward. To `read`, or where
 * sessions open so, it shows as a chat, and a session not yet open then runs
 * nothing.
 */
export async function openSession(session: Session, spot: Spot = "tab", read?: boolean) {
  const open = panes.find((pane) => pane.key === keyOf(session)) as TermPane | undefined;
  const pane = open ?? paneFor(session);
  // A tab already open keeps its face, unless its chat was asked for.
  const reads = read ?? (!open && chatFirst(session.agent, session.host));
  // A terminal that opens behind its chat stays out of sight, so it takes no place on the graphics card.
  if (reads && !open) pane.body.hidden = true;
  showPane(pane, spot); // A pane is measured only while it is on screen.
  if (reads) return showChat(pane, true);
  if (!open && (await launch(pane, "open", { session: refOf(session) }))) follow(pane);
}

/** Makes `pane` the one the keys go to, marked as such while more than one is on screen. */
export function activate(pane: Pane) {
  const changed = state.active !== pane;
  state.active = pane;
  const all = groups(state.layout);
  for (const group of all) group.box?.node.classList.toggle("active", group.tabs.includes(pane) && all.length > 1);
  if (changed) followPane(pane);
  markSides();
}

/** Shows a section of the side panel for `pane`, or hides it when it already shows for that pane. */
export function sideFor(pane: Pane, section: "changes" | "files" | "web") {
  const same = state.active === pane;
  const showing = sectionShown(section) && same;
  activate(pane);
  if (showing) return showSection(section, false);
  // A pane made active is followed already.
  if (same) followPane(pane);
  showSection(section, true);
}

/**
 * Points the side panel at the folder `pane` works in: an agent's session
 * folder, with the session, or where a shell is now.
 */
async function followPane(pane: Pane) {
  const context = await contextOf(pane);
  if (context && state.active === pane) followContext(context);
}

/** What `pane` works in: an agent's session folder, with the session, or where a shell is now. */
export async function contextOf(pane: Pane | null) {
  if (!pane || pane.host) return null;
  const session = sessionByKey(pane.key);
  if (session?.folder) return { root: session.folder, session: refOf(session) };
  if (pane.id === null) return null;
  const { folder } = await paneCall("folder", { pane: pane.id }).catch(() => ({ folder: undefined }));
  if (!folder) return null;
  // A shell's tab names where it is now, as it changes folder.
  const shown = folder.replace(/^\/Users\/[^/]+/, "~");
  if (pane.shell) pane.where = shown;
  return { root: folder, session: null };
}

/**
 * Gives the keys to the pane on screen `by` places after the active one, or
 * nearest it toward `by`, "left", "right", "up" or "down": of the panes on
 * that side and level with it, the closest, then the one sharing the most
 * edge. Out of the terminal, the terminal comes into view first.
 */
export function goToPane(by: number | "left" | "right" | "up" | "down") {
  if (state.view !== "shell") return show("shell");
  if (!shown.length) return;
  let to: Pane | null = null;
  if (typeof by === "number") {
    const at = shown.findIndex((pane) => pane === state.active);
    to = at < 0 ? shown[0] : shown[(at + by + shown.length) % shown.length];
  } else if (state.active && shown.includes(state.active)) {
    const from = state.active.node.getBoundingClientRect();
    const across = by === "left" || by === "right";
    let best: { pane: Pane; gap: number; shared: number } | null = null;
    for (const pane of shown) {
      const box = pane.node.getBoundingClientRect();
      const gap = { left: from.left - box.right, right: box.left - from.right, up: from.top - box.bottom, down: box.top - from.bottom }[by];
      const shared = across
        ? Math.min(from.bottom, box.bottom) - Math.max(from.top, box.top)
        : Math.min(from.right, box.right) - Math.max(from.left, box.left);
      if (pane === state.active || gap < -1 || shared < 1) continue;
      if (!best || gap < best.gap - 1 || (gap <= best.gap + 1 && shared > best.shared)) best = { pane, gap, shared };
    }
    to = best?.pane ?? null;
  }
  if (!to) return;
  activate(to);
  to.face.focus();
}

/**
 * Opens the user's own shell in a new tab, under `name` if given: in
 * `folder`, or else where the active pane works now, as a new tab in
 * Terminal starts where the last one is, or where the last session ran.
 * Beside a pane on a host it opens on that host, as it does given a `host`,
 * by a name Deck knows or an address.
 */
export async function openShell(folder?: string | null, how: Direction | "tab" = "tab", name?: string, host = folder ? undefined : state.active?.host): Promise<TermPane | null> {
  const beside = folder || host ? null : state.active?.id ?? null;
  // On a host, no folder asks for the one kept for it, or its home.
  folder ??= host ? "" : state.active?.folder ?? state.snapshot.last_folder ?? "~";
  const pane = Object.assign(addPane(name ?? host ?? "Shell", folder, null, undefined, host), { shell: true, name });
  showPane(pane, how);
  const reply = await launch(pane, "shell", { folder, beside, host });
  if (!reply) return null;
  pane.folder = reply.folder ?? folder;
  follow(pane);
  return pane;
}

/**
 * Starts a new session with `agent` in a domain, under `name` if one is
 * given, and opens it in a pane. A fork of a session runs as a chat that
 * holds what came before the row it forks from, with that row's words typed.
 */
export async function startSession(domain: DomainId, folder: string, name: string | null, agent: Agent = "claude", { host, acp, chat: asked }: { host?: string; acp?: string; chat?: boolean } = {}, fork?: { session: SessionKey; row: string; text: string; settings: Record<string, string> }) {
  const pane = addPane(name ?? "New session", folder, null, agent, host);
  showPane(pane);
  const chat = !!fork || (asked ?? chatFirst(agent, host));
  pane.draft = fork?.text;
  pane.wanted = fork?.settings;
  pane.begun = { domain, agent, folder, name, host, acp, fork: fork && { session: fork.session, row: fork.row } };
  if (!(await begin(pane, chat))) return;
  arrange();
  if (chat) showChat(pane, true);
}

/**
 * Starts `pane`'s new session as it was begun, as a chat or in its terminal.
 * An agent stores a session only once it is told something, and one the pane
 * let go before then is gone, so a new session that changes face starts again.
 */
export async function begin(pane: TermPane, chat: boolean) {
  const reply = await launch(pane, "start", { ...pane.begun, chat });
  if (!reply) return false;
  pane.key = keyOf(reply.session!);
  if (chat) {
    // Its agent runs with no terminal, and tells its chat what it does.
    pane.runs = "chat";
    pane.chat?.set({ live: true, held: false });
    listen(pane);
  } else {
    follow(pane);
  }
  await run("snapshot");
  return true;
}

/** Asks the core to run a process in a pane. Resolves to the reply, or to null when refused. */
export async function launch(pane: TermPane, command: string, args: object) {
  pane.asked = true;
  try {
    const { rows, cols } = pane.term;
    const light = look.mode === "light";
    const reply = await paneCall(command, { ...args, rows, cols, light });
    if (!panes.includes(pane)) {
      paneCall("close", { pane: reply.pane }).catch(() => {});
      return null;
    }
    // Another Deck runs it: the tab stays, with the keeper's name to ask again by Run again.
    if (reply.elsewhere) {
      Object.assign(pane, { keeper: reply.keeper ?? null, elsewhere: true, ended: true });
      pane.term.write("\x1b[2mOpen in another Deck. Close it there, then Run again.\x1b[0m\r\n");
      rememberSoon();
      return null;
    }
    // A shell kept in the background has ended since.
    if (reply.pane === undefined) {
      closePane(pane);
      return null;
    }
    Object.assign(pane, { id: reply.pane, keeper: reply.keeper ?? null, born: Date.now(), light: pane.host ? undefined : light, runs: "terminal", ended: false, elsewhere: false });
    pane.chat?.set({ live: false, held: true });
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
    complain(error as Error);
    closePane(pane);
    return null;
  }
}

export function addPane(name: string, folder: string | null | undefined, key: string | null, agent = key?.split("/")[0] as Agent | undefined, host?: string) {
  const mark = agentMark(agent, host);
  mark.setAttribute("aria-label", AGENTS[agent!] ?? "Shell");
  const title = el("span", { className: "title", textContent: name });
  const body = el("div", { className: "term" });
  // Its parts are made one after another below, as each needs the pane to act on.
  const pane = { serial: ++serials, id: null, key, keeper: null, agent, folder, host, title, dots: [], ended: false, heard: Date.now(), sent: Promise.resolve(), wheel: 0 } as unknown as TermPane;
  pane.status = new Status();
  pane.again = button("", icon("again"), "Run again", () => restart(pane));
  pane.body = body;
  if (readable(agent, host)) pane.faces = facesFor(pane);
  pane.tools = el("span", { className: "tools" }, pane.faces, pane.again);
  // Its tab: the agent's sign with how it is doing in its corner, its name, and a button to close it.
  pane.mood = el("span", { className: "dot idle" });
  const close = button("close", icon("close"), "Stop and close", () => stopPane(pane));
  pane.tab = el("div", { className: "tab" }, el("span", { className: "kind" }, mark, pane.mood), title, close);
  pane.tab.setAttribute("role", "tab");
  // A press brings the tab forward at once, as in a browser, and may go on to
  // carry it. The click that ends it gives the keys back to the terminal.
  const onTab = (event: MouseEvent) => !targetOf(event).closest("button, input");
  pane.tab.addEventListener("pointerdown", (event) => event.button === 0 && onTab(event) && (state.active !== pane || !shown.includes(pane)) && showPane(pane));
  pane.tab.addEventListener("click", (event) => onTab(event) && pane.face.focus());
  pane.tab.addEventListener("auxclick", (event) => event.button === 1 && stopPane(pane));
  pane.tab.addEventListener("dblclick", (event) => onTab(event) && rename(title, renamer(pane)));
  pane.tab.addEventListener("contextmenu", (event) => sessionMenu(event, sessionByKey(pane.key), pane, title));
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
  pane.term = new Terminal({ ...options, linkHandler, ...dressOf(pane) });
  pane.tone = toneOf(pane);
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
  // While its chat shows, the keys go there, and the terminal's own text is left as it is.
  pane.face = {
    focus: () => (pane.reads ? pane.chat!.focus() : pane.term.focus()),
    fit: () => fitPane(pane),
    // A program on the alternate screen draws all of it, and keeps what it drew.
    clear: () => !pane.reads && pane.term.buffer.active.type === "normal" && pane.term.clear(),
    find: () => !pane.reads && openFind(pane),
    drop: (paths) => (pane.reads ? pane.chat!.drop(paths) : pastePaths(pane, paths)),
    restyle: (turned) => restyle(pane, turned),
    foreign: () => foreign(pane),
    close() {
      pane.chat?.show(false);
      pane.watch.disconnect();
      pane.term.dispose();
    },
  };
  pane.node.addEventListener("focusin", () => state.active !== pane && activate(pane));
  panes.push(pane);
  labelKeys();
  return pane;
}

/** The switch between a session's chat and its terminal, on its tab's strip. */
export const facesFor = (pane: TermPane) =>
  el("span", { className: "faces", hidden: pane.agent === "acp" }, button("", icon("chat"), "Chat", () => showChat(pane, true)), button("on", icon("shell"), "Terminal", () => showChat(pane, false)));

const closed: Pick<Pane, "key" | "shell" | "folder" | "name" | "host">[] = []; // What the panes closed by hand ran, the last closed last, so they can open again.

/** Stops and closes `pane` at the person's word, and remembers what it ran. */
export function stopPane(pane: Pane) {
  if (sessionByKey(pane.key) || pane.shell) closed.push({ key: pane.key, shell: pane.shell, folder: pane.folder, name: pane.name, host: pane.host });
  if (closed.length > 20) closed.shift();
  closePane(pane);
}

/** Opens the pane closed last again: its session, or a shell in its folder under its name. */
export function reopenClosed(): unknown {
  const last = closed.pop();
  if (!last) return;
  if (last.shell) return openShell(last.folder, "tab", last.name, last.host);
  const session = sessionByKey(last.key);
  return session ? openSession(session) : reopenClosed();
}

/** Brings forward the tab `by` places after the one in front of the active group, round its ends. */
export function goToTab(by: number) {
  const tabs = leafOf(state.active)?.leaf.tabs;
  if (!tabs) return panes.length ? showPane(panes[0]) : undefined;
  showPane(tabs[(tabs.indexOf(state.active!) + by + tabs.length) % tabs.length]);
}

/** Brings forward the tab at `at` of the group in front, counted from its end when negative. */
export function tabAt(at: number) {
  const tabs = leafOf(state.active)?.leaf.tabs ?? panes;
  const tab = tabs.at(at);
  if (tab) showPane(tab);
}

/** Brings the next open session that waits for the person, else the next that finished out of sight. */
export function goToWaiting() {
  const now = Date.now();
  const of = (mood: string) => panes.filter((pane) => moodOf(pane, now) === mood);
  const waiting = of("blocked").length ? of("blocked") : of("ready");
  if (!waiting.length) return toast("No session needs you.");
  showPane(waiting[(waiting.findIndex((pane) => pane === state.active) + 1) % waiting.length]);
}

/** Takes `pane`'s tab out of its group, and gives the keys to the tab that comes forward there, or else to the first group's. */
function untab(pane: Pane) {
  const group = leafOf(pane)?.leaf;
  unplace(pane);
  if (state.active === pane) state.active = (group?.tabs.length ? group.front : groups(state.layout)[0]?.front) ?? null;
}

/**
 * Takes a shell's tab away and leaves it running in the background, also
 * once Deck quits, until it ends or is shown again. The open list keeps it.
 */
export function sendAway(pane: Pane) {
  if (!panes.includes(pane) || !canSendAway(pane)) return;
  pane.away = true;
  paneCall("background", { pane: pane.id, on: true }).catch(complain);
  untab(pane);
  if (!state.layout && state.view === "shell") show("map");
  else arrange();
}

/** Whether `pane` can run in the background: a shell running in its own terminal. */
export const canSendAway = (pane: Pane) => Boolean(pane.shell && pane.id !== null && !pane.ended && (pane as TermPane).runs === "terminal" && !pane.away);

export function closePane(pane: Pane) {
  if (!panes.includes(pane)) return;
  if (pane.id !== null) {
    paneCall("close", { pane: pane.id })
      .catch(() => {})
      .then(() => run("snapshot"));
  }
  // So does the shell kept beneath its chat.
  const beneath = (pane as TermPane).beneath;
  if (beneath) paneCall("close", { pane: beneath.id }).catch(() => {});
  pane.face.close();
  for (const part of [pane.node, pane.tab, pane.tools]) part.remove();
  panes.splice(panes.indexOf(pane), 1);
  // The map takes over when no tab is left.
  untab(pane);
  if (!state.layout && state.view === "shell") show("map");
  else arrange();
}

/** Runs a pane's session or shell again in a new pane that takes its place, on screen or off. */
async function restart(pane: Pane) {
  const session = sessionByKey(pane.key);
  if (!panes.includes(pane) || (!session && !pane.shell)) return;
  // A shell starts again as itself, whatever it ran.
  const fresh = pane.shell
    ? Object.assign(addPane(pane.name ?? pane.host ?? "Shell", pane.folder, null, undefined, pane.host), { shell: true, name: pane.name })
    : addPane(paneName(pane), pane.folder, pane.key, pane.agent, pane.host);
  fresh.where = pane.where; // Where a shell has moved to since it started.
  // The new pane takes the old one's tab place before the old one closes.
  const group = leafOf(pane)?.leaf;
  if (group) {
    group.tabs.splice(group.tabs.indexOf(pane), 0, fresh);
    if (group.front === pane) group.front = fresh;
  }
  if (state.active === pane) state.active = fresh;
  closePane(pane);
  // One another Deck ran is asked for again, and starts afresh once that one has let it go.
  const keeper = pane.elsewhere ? pane.keeper : undefined;
  const reply = pane.shell
    ? await launch(fresh, "shell", { folder: pane.folder, host: pane.host, keeper })
    : await launch(fresh, "open", { session: refOf(session!), keeper });
  if (reply) follow(fresh);
}
