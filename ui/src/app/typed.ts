// A shell that runs an agent typed at its prompt, as `claude`, `codex` or
// `agy`: its tab becomes the session's, which can show as a chat, and turns
// back into the shell when the session ends.

import type { Agent, PaneReply } from "../shared/types";
import { agentMark, AGENTS } from "./icons";
import { renderList } from "./list";
import { tick } from "./moods";
import { facesFor, launch } from "./panes";
import { fitPane } from "./redraw";
import { paneCall } from "./requests";
import { rememberSoon } from "./restore";
import { paneName, readable } from "./sessions";
import { run } from "./snapshot";
import { keyOf, panes, refOf, sessionByKey, state, type TermPane } from "./state";
import { follow } from "./terminal";
import { complain, toast } from "./toast";

const AFTER = [300, 1200, 3000]; // Milliseconds after a line is typed in a shell that Deck looks at what it runs.
const EVERY = 2000; // Milliseconds between looks while a shell runs an agent, to see it end.
const GRACE = 2500; // Milliseconds a shell has to start the agent it was told to run again.
const REFRESH = 3000; // Milliseconds between readings of the agents' sessions while one typed is not yet found.

let refreshed = 0; // When the agents' sessions were last read for a session typed in a shell.
const looking = new WeakSet<TermPane>(); // The shells being looked at now, which are not looked at twice at once.

/** Looks at what a shell on this Mac runs soon after a line, a Control-C or a Control-D is typed there. */
export function watchTyped(pane: TermPane, data: string) {
  if (!pane.shell || pane.host || !/[\r\x03\x04]/.test(data)) return;
  for (const wait of AFTER) setTimeout(() => look(pane), wait);
}

setInterval(() => {
  for (const pane of panes as TermPane[]) if (pane.typed) look(pane);
}, EVERY);

/**
 * Turns a shell's tab into the session of the agent it runs in front of
 * itself, finding the session among the agents' own once they list it, or
 * back into the shell once the agent has ended.
 */
async function look(pane: TermPane) {
  const id = pane.id;
  if (!pane.shell || pane.host || pane.runs !== "terminal" || id === null || looking.has(pane)) return;
  looking.add(pane);
  try {
    const reply: PaneReply | null = await paneCall("typed", { pane: id }).catch(() => null);
    if (!reply || pane.id !== id || pane.runs !== "terminal") return;
    // A session going back to the agent's own interface has a moment to start it.
    if (!reply.agent) return void (pane.typed && Date.now() - pane.typed.since > GRACE && leave(pane));
    if (pane.typed?.agent !== reply.agent) await become(pane, reply.agent, reply.light);
    else if (pane.light !== reply.light) {
      // A shell given back to the agent may have been dressed for another mode.
      pane.light = reply.light;
      pane.face.restyle(false);
    }
    // The agent says which session it has open, which its own resuming changes.
    const named = reply.session && keyOf(reply.session);
    if (named ? named !== pane.key : !pane.key) find(pane, named);
  } finally {
    looking.delete(pane);
  }
}

/**
 * Marks a shell's tab as the agent's, with the switch to its chat once its
 * session is found, and draws it as an agent's pane: in the theme's tone, and
 * turned over when the agent draws for the other mode, as `light` says.
 */
async function become(pane: TermPane, agent: Agent, light?: boolean) {
  if (pane.typed) leave(pane);
  const known = new Set(state.snapshot.sessions.filter((session) => session.agent === agent).map(keyOf));
  const { folder } = await paneCall("folder", { pane: pane.id }).catch(() => ({ folder: undefined }));
  pane.typed = { agent, since: Date.now(), folder: folder ?? pane.folder ?? null, known };
  Object.assign(pane, { agent, light });
  pane.face.restyle(false);
  mark(pane, agent);
  if (readable(agent) && !pane.faces) {
    pane.faces = facesFor(pane);
    pane.tools.prepend(pane.faces);
  }
  if (pane.faces) pane.faces.hidden = !pane.key;
  tick();
}

/**
 * Finds the session a shell's agent runs: the one the agent notes it has
 * open, or else its command named, once the agents list it. Where neither
 * says, it is the first new one of that agent in the folder it was typed in,
 * or one there that changed since. The agents' sessions are read again now
 * and then until it is found.
 */
function find(pane: TermPane, named?: string) {
  const typed = pane.typed!;
  const there = (folder: string | null) => !!folder && !!typed.folder && same(folder, typed.folder);
  const sessions = state.snapshot.sessions.filter((session) => session.agent === typed.agent && !session.host && there(session.folder));
  // What the agent named is waited for; a guess is made only when it names nothing.
  const guessed = () => sessions.find((session) => !typed.known.has(keyOf(session))) ?? sessions.filter((session) => session.updated * 1000 >= typed.since - 2000).sort((a, b) => b.updated - a.updated)[0];
  const found = named ? sessionByKey(named) : guessed();
  if (!found) {
    if (Date.now() - refreshed > REFRESH) {
      refreshed = Date.now();
      run("refresh");
    }
    return;
  }
  // A chat of another session, which the agent left, is put away.
  if (pane.chat && pane.key !== keyOf(found)) putChatAway(pane);
  pane.key = keyOf(found);
  pane.title.textContent = paneName(pane);
  if (pane.faces) pane.faces.hidden = false;
  renderList();
  rememberSoon();
  tick();
}

/** Lets go of a tab's chat, and shows its terminal. */
function putChatAway(pane: TermPane) {
  pane.chat!.show(false);
  pane.chat!.node.remove();
  pane.chat = undefined;
  pane.reads = false;
  pane.body.hidden = false;
}

/** Whether two folders are one, as the system and an agent may each write it, through `/private` on macOS. */
const same = (a: string, b: string) => a.replace(/^\/private\//, "/") === b.replace(/^\/private\//, "/");

/** Turns a tab that ran an agent typed in its shell back into the shell's, its chat put away. */
export function leave(pane: TermPane) {
  Object.assign(pane, { typed: undefined, agent: undefined, key: null, light: undefined });
  mark(pane, undefined);
  pane.faces?.remove();
  pane.faces = undefined;
  if (pane.chat) putChatAway(pane);
  pane.body.hidden = false;
  // A shell shows its person's own colours again.
  pane.face.restyle(false);
  pane.status.clear();
  pane.title.textContent = paneName(pane);
  if (state.active === pane) pane.face.focus();
  fitPane(pane);
  renderList();
  rememberSoon();
  tick();
}

/** Puts the agent's mark on a tab, or the shell's. */
function mark(pane: TermPane, agent: Agent | undefined) {
  const sign = agentMark(agent);
  sign.setAttribute("aria-label", AGENTS[agent!] ?? "Shell");
  pane.tab.querySelector(".kind .agent")?.replaceWith(sign);
}

/** Stops the agent a shell runs, and waits for the shell to have its terminal back. False when the agent would not stop. */
export async function stopTyped(pane: TermPane) {
  const id = pane.id!;
  await paneCall("stop_typed", { pane: id }).catch(complain);
  for (let wait = 0; wait < 50; wait++) {
    const reply: PaneReply | null = await paneCall("typed", { pane: id }).catch(() => null);
    if (!reply?.agent) return true;
    await new Promise((done) => setTimeout(done, 100));
  }
  toast("The agent did not stop.");
  return false;
}

/** Stops the agent a shell runs, so its chat can run the session, and keeps the shell beneath the chat. */
export async function handOver(pane: TermPane) {
  const kept = { id: pane.id!, keeper: pane.keeper };
  if (!(await stopTyped(pane))) return false;
  pane.beneath = kept;
  return true;
}

/**
 * Gives a tab whose chat ran a session typed in its shell back to that shell,
 * or to a new one in the session's folder when none is kept. With `resume`,
 * the shell then runs the session in the agent's own interface again.
 */
export async function backToShell(pane: TermPane, resume: boolean) {
  const session = sessionByKey(pane.key);
  const folder = session?.folder ?? pane.typed?.folder ?? pane.folder ?? "~";
  if (pane.beneath) {
    Object.assign(pane, { id: pane.beneath.id, keeper: pane.beneath.keeper, beneath: undefined, runs: "terminal", ended: false, born: Date.now() });
    paneCall("resize", { pane: pane.id, rows: pane.term.rows, cols: pane.term.cols }).catch(() => {});
    follow(pane);
    rememberSoon();
  } else if (await launch(pane, "shell", { folder })) {
    follow(pane);
  } else {
    return;
  }
  pane.chat?.set({ live: false, held: resume });
  if (!resume || !session) return leave(pane);
  pane.typed = { agent: session.agent, since: Date.now(), folder, known: new Set() };
  // The agent resumes a session only from its folder, which the core goes to first.
  await paneCall("retype", { pane: pane.id, session: refOf(session) }).catch(complain);
}
