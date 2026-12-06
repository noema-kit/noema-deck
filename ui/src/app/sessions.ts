// A session, or the pane that runs it, wherever it shows: what it is called
// and how it is renamed, how it opens, and what a right click on it offers.

import type { Agent, DomainId, Session, SessionKey } from "../shared/types";
import { copy } from "../side/panel";
import { menu, menuItem, menuRule } from "../shared/menu";
import { showChat } from "./chats";
import { renderList } from "./list";
import { canSendAway, openSession, sendAway, showPane, startSession, stopPane } from "./panes";
import { showOutside } from "./requests";
import { remember } from "./restore";
import { rename } from "./rows";
import { run } from "./snapshot";
import { choices, type Pane, refOf, sessionByKey, type TermPane } from "./state";

/** What a pane is called: its session's title, or the name given to its shell. */
export function paneName(pane: Pane): string {
  return sessionByKey(pane.key)?.title ?? pane.name ?? (pane.shell ? (pane.host ?? "Shell") : "New session");
}

/** The name a pane or a session goes by, and how a new one is given to it. */
export function renamer(pane?: Pane | null, session?: Session | null) {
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

/** Takes a session out of a domain. */
export const unassign = (domain: DomainId, session: SessionKey) => run("unassign", { domain, session: refOf(session) });

/** Whether Deck can fork a session, or the one a tab runs: Claude Code's and Codex's, on this Mac. */
export const forkable = (session: { agent?: Agent; host?: string | null }) => (session.agent === "claude" || session.agent === "codex") && !session.host;

/**
 * Starts a new chat that holds a session up to the person's message `row`,
 * with `text` typed in it, or the whole session when `row` is empty, running
 * with `settings`. It joins the session's first domain, in its folder.
 */
export function forkSession(session: Session, row = "", text = "", settings: Record<string, string> = {}) {
  startSession(session.domains[0], session.folder ?? "~", `${session.title} (fork)`, session.agent, {}, { session: refOf(session), row, text, settings });
}

/** How a session's agent resumes it in a terminal of one's own, from its folder. */
function resumeCommand(session: Session) {
  const run = { claude: `claude --resume ${session.id}`, codex: `codex resume ${session.id}`, antigravity: `agy --conversation ${session.id}` }[session.agent as "claude" | "codex" | "antigravity"];
  if (!run) return null;
  const folder = session.folder && (/\s/.test(session.folder) ? `"${session.folder}"` : session.folder);
  return folder ? `cd ${folder} && ${run}` : run;
}

/**
 * What a right click on a session or a shell offers, in the list, the domain
 * panel or on its tab: opening it, and how; forking and renaming it; copying
 * what finds it again; its folder; and letting it go. `domain` is the domain
 * of a row it may leave.
 */
export function sessionMenu(event: MouseEvent, session: Session | undefined, pane: Pane | undefined, title: HTMLElement, domain?: DomainId) {
  event.preventDefault();
  const term = pane as TermPane | undefined;
  const host = pane?.host ?? session?.host ?? undefined;
  const folder = (term?.where ?? pane?.folder ?? session?.folder) || null;
  const items: HTMLElement[] = [];
  if (pane) items.push(menuItem("Show", () => showPane(pane)));
  else if (session) items.push(menuItem("Open", () => openSession(session)));
  if (session && readable(session.agent, session.host) && session.agent !== "acp") {
    if (!pane) items.push(menuItem("Open as a chat", () => openSession(session, "tab", true)));
    else if (term?.faces) items.push(menuItem(term.reads ? "Show the terminal" : "Show as a chat", () => (showPane(term), showChat(term, !term.reads))));
  }
  if (session && !pane) items.push(menuItem("Open to the side", () => openSession(session, "row")), menuItem("Open below", () => openSession(session, "column")));
  if (session && forkable(session) && session.domains.length) items.push(menuItem("Fork", () => forkSession(session)));
  const apply = renamer(pane, session);
  if (apply) items.push(menuItem("Rename…", () => rename(title, apply)));
  items.push(menuRule());
  const command = session && !host ? resumeCommand(session) : null;
  if (session) items.push(menuItem("Copy session ID", () => copy(session.id)));
  if (command) items.push(menuItem("Copy resume command", () => copy(command)));
  if (folder && !host) items.push(menuItem("Show folder in Finder", () => showOutside(folder)));
  items.push(menuRule());
  if (domain !== undefined && session) items.push(menuItem("Remove from this domain", () => unassign(domain, session)));
  if (pane && canSendAway(pane)) items.push(menuItem("Run in background", () => sendAway(pane)));
  if (pane) {
    const close = menuItem("Stop and close", () => stopPane(pane));
    close.classList.add("danger");
    items.push(close);
  }
  // A line parts two groups, never stands at an end or beside another.
  const kept = items.filter((item, at) => item.tagName !== "HR" || (at > 0 && at < items.length - 1 && items[at + 1].tagName !== "HR"));
  menu(event.currentTarget as HTMLElement, kept, { x: event.clientX, y: event.clientY });
}

/** Whether Deck can show an agent's session as a chat: any agent's on this machine, and Claude Code's on a host. */
// On a host, Deck starts only Claude Code, which also runs there as a chat.
export const readable = (agent?: Agent, host?: string | null) => !!agent && (!host || agent === "claude");
/** Whether a session opens as a chat: where it can, once the person chose so in Settings. */
// An agent named in Settings runs only as a chat.
export const chatFirst = (agent?: Agent, host?: string | null) => (choices.opensAs === "chat" || agent === "acp") && readable(agent, host);
