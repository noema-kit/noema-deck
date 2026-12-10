// A session's tab as a chat: read from the agent's own record, and running
// the agent with no terminal while the person talks to it there.

import { openSettings } from "../settings/settings";
import type { Agent, ChatAnswer, ChatReply, FilesReply, PaneReply, Picture, Plan } from "../shared/types";
import { shortPath } from "../shared/path";
import { openPage, openTarget, showSection } from "../side/side";
import { isLocal } from "../side/web";
import { agentMark, agentName, icon, type ICONS } from "./icons";
import { moodOf, seen, tick } from "./moods";
import { activate, begin, launch, openShell, showPane } from "./panes";
import { fitPane } from "./redraw";
import { paneCall, send, showOutside } from "./requests";
import { rememberSoon } from "./restore";
import { forkable, forkSession } from "./sessions";
import { run } from "./snapshot";
import { choices, keyOf, panes, refOf, sessionByKey, type TermPane } from "./state";
import { drawers, follow } from "./terminal";
import { backToShell, handOver, leave, stopTyped } from "./typed";
import { complain, toast } from "./toast";

/**
 * Shows a session's tab as a chat, read from the agent's own record, or as
 * its terminal again. A tab opened only to read starts its session once its
 * terminal is wanted.
 */
export async function showChat(pane: TermPane, on: boolean) {
  if (!pane.key || !pane.faces || !panes.includes(pane)) return;
  // An agent named in Settings has no terminal.
  if (!on && pane.agent === "acp") return;
  if (on && !pane.chat) {
    const { makeChat } = await import("../chat/chat");
    if (pane.chat) return showChat(pane, on);
    // A tab closed while the chat loaded has no use for one.
    if (!panes.includes(pane)) return;
    // A new session is known by the agent's own ID once the agent chose it.
    const session = () => ({ agent: pane.key!.split("/")[0], id: pane.key!.split("/")[1] });
    // A session started in a folder as it was typed is told its full path once it is listed.
    const folder = sessionByKey(pane.key)?.folder ?? pane.folder;
    // This Mac's files are no host's: a chat on a host lists, opens and compares none.
    const here = !pane.host;
    const chat = makeChat(
      folder,
      {
        agent: agentName(sessionByKey(pane.key) ?? { agent: session().agent as Agent }),
        mark: () => agentMark(pane.agent, pane.host),
        // Antigravity's rows as it runs are not its transcript's; an agent named in Settings has none Deck reads.
        record: pane.agent === "antigravity" ? "own" : pane.agent === "acp" ? "none" : "same",
        read: (bounds) => send<ChatReply>("chat", { command: "read", args: { session: session(), ...bounds } }),
        open: here ? (path, line) => openTarget(path, line) : undefined,
        changes: here ? () => (activate(pane), showSection("changes", true)) : undefined,
        // A page on this Mac shows in the side panel, others in the browser.
        web: (address) => (isLocal(address) ? openPage(address) : showOutside(address)),
        outside: showOutside,
        icon: (name) => icon(name as keyof typeof ICONS),
        // A plan's limits, as Settings › Usage reads them: Claude Code and Antigravity are asked, Codex's are in its records. None on a host, or for an agent named in Settings.
        limits: here && pane.agent !== "acp" ? (fresh) => planOf(pane.agent!, fresh) : undefined,
        usage: () => openSettings("usage"),
        wake: () => converse(pane),
        wakes: () => choices.wakesOn === "open",
        send: (text, pictures) => say(pane, text, pictures),
        stop: () => pane.runs === "chat" && paneCall("interrupt", { pane: pane.id }).catch(complain),
        answer: (ask, answer) => answerAsk(pane, ask, answer),
        // An agent that takes a setting with its next turn tells it at once.
        set: (setting, value) => pane.runs === "chat" && paneCall("set", { pane: pane.id, setting, value }).then((reply) => reply.events && pane.chat?.tell(reply.events), complain),
        take: () => release(pane).then(() => pane.face.focus()),
        retry: () => void retry(pane),
        terminal: () => showChat(pane, false),
        quit: pane.shell ? () => quit(pane) : undefined,
        names: here ? async () => (await send<FilesReply>("files", { command: "names", args: { folder } })).names ?? [] : undefined,
        file: async (path) => (await send<FilesReply>("files", { command: "read", args: { path } }).catch(() => null))?.file?.picture ?? null,
        picture: async (row, nth, from) => {
          const found = (await send<ChatReply>("chat", { command: "picture", args: { session: session(), row, nth, from } }).catch(() => null))?.picture;
          return found ? `data:${found.kind};base64,${found.data}` : null;
        },
        drafted: rememberSoon,
        tell: toast,
        subagent: (id) => send<ChatReply>("chat", { command: "agent", args: { session: session(), agent: id } }),
        halt: (job) => pane.runs === "chat" && paneCall("halt", { pane: pane.id, job }).catch(complain),
        fork: forkable(pane)
          ? (row, text, settings) => {
              const listed = sessionByKey(pane.key);
              if (listed) forkSession(listed, row, text, settings);
            }
          : undefined,
        // Claude Code keeps the files it edits as they were before each message.
        restore: pane.agent === "claude" ? (row) => restoreFiles(pane, row) : undefined,
        run: (code) => runBeside(pane, code),
      },
      pane.draft,
      pane.wanted,
    );
    pane.chat = chat;
    chat.set({ live: pane.runs === "chat", held: pane.runs === "terminal" });
    if (pane.early) chat.tell(pane.early.splice(0));
    pane.node.append(chat.node);
  }
  pane.reads = on;
  pane.handing = false;
  pane.body.hidden = on;
  drawers();
  pane.chat?.show(on);
  [...pane.faces.children].forEach((face, at) => face.classList.toggle("on", at === (on ? 0 : 1)));
  pane.face.focus();
  rememberSoon();
  if (on) return;
  fitPane(pane);
  // The face turns at once, and the session's program changes after: the terminal runs the session itself,
  // so a chat's agent at work finishes its turn first.
  if (pane.runs === "chat" && working(pane)) {
    pane.handing = true;
    return toast("The terminal takes over when the agent is done.");
  }
  if (pane.runs === "chat" && !(await release(pane))) return;
  // A session typed in a shell runs there again.
  if (pane.shell) return pane.runs === "terminal" ? undefined : backToShell(pane, true);
  const session = await askListed(pane);
  if (session === null) return;
  if (!session) return void (pane.begun && (await begin(pane, false)));
  if (await launch(pane, "open", { session: refOf(session) })) follow(pane);
}

/**
 * Ends a session typed in a shell and gives the tab back to the shell, unless
 * its agent is at work: the agent the shell runs, or its chat's.
 */
async function quit(pane: TermPane) {
  if (pane.runs === "terminal") {
    if (!atWork(pane) && (await stopTyped(pane))) leave(pane);
    return;
  }
  if (pane.runs === "chat" && !(await release(pane))) return;
  backToShell(pane, false);
}

/** An agent's plan limits, as last known, or `fresh` from the agent where it answers `/usage`. */
async function planOf(agent: Agent, fresh: boolean) {
  const ask = fresh && agent !== "codex";
  const plans = await send<Plan[]>("limits", ask ? { ask, agent } : { ask: false });
  return plans.find((plan) => plan.agent === agent) ?? null;
}

/**
 * Whether the agent a pane runs says it is at work, so it is not ended for
 * the other face; says so when it is. One that waits for the person, as for a
 * plan to be approved, may be ended, and the other face goes on from there.
 */
function atWork(pane: TermPane) {
  const busy = working(pane);
  if (busy) toast("The agent is at work. Stop it, or wait for it.");
  return busy;
}

const working = (pane: TermPane) => !pane.ended && pane.status.now?.state === "working";

/** Gives the terminal the session it was turned to while the chat's agent worked, once that agent is done. */
function handOn(pane: TermPane) {
  if (pane.handing && !pane.reads && !working(pane)) void showChat(pane, false);
}

/**
 * Ends the program a session's tab runs, so the session's other face can run
 * it, and leaves the tab. An agent at work is left to it: false then.
 */
async function release(pane: TermPane) {
  const id = pane.id;
  if (id === null) return true;
  if (atWork(pane)) return false;
  // A shell that runs the session stays, beneath the chat.
  if (pane.shell && pane.runs === "terminal") {
    if (!(await handOver(pane))) return false;
    letGo(pane);
    rememberSoon();
    tick();
    return true;
  }
  letGo(pane);
  pane.term.reset();
  await paneCall("close", { pane: id }).catch(() => {});
  rememberSoon();
  tick();
  return true;
}

/**
 * Tries again to run a chat another app ran. One another Deck holds is asked
 * for again; a Codex whose thread the Codex app held starts afresh.
 */
async function retry(pane: TermPane) {
  const { id, keeper } = pane;
  if (id === null) return converse(pane, keeper);
  letGo(pane);
  await paneCall("close", { pane: id }).catch(() => {});
  return converse(pane);
}

/** Forgets the process a tab ran, with what its chat's agent `said` of it. What followed its output sees that the process is no longer the pane's. */
function letGo(pane: TermPane, said?: string) {
  Object.assign(pane, { id: null, keeper: null, asked: false, runs: undefined, elsewhere: false });
  pane.status.clear();
  pane.chat?.set({ live: false, held: false, said });
}

/**
 * Runs a session's agent as a chat on its tab, with no terminal, or finds
 * the one `keeper` still runs so, and passes on what it tells until it ends.
 * True once it runs.
 */
export function converse(pane: TermPane, keeper?: string | null) {
  if (pane.runs === "chat") return Promise.resolve(true);
  return (pane.starting ??= startChat(pane, keeper).finally(() => (pane.starting = undefined)));
}

async function startChat(pane: TermPane, keeper?: string | null) {
  const session = await askListed(pane);
  if (session === null) return false;
  if (!session) return Boolean(pane.begun) && begin(pane, true);
  pane.asked = true;
  try {
    const reply = await paneCall("open", { session: refOf(session), rows: pane.term.rows, cols: pane.term.cols, chat: true, keeper });
    // Another Deck runs it: this one reads the record, and keeps the keeper's name to ask again.
    if (reply.elsewhere && panes.includes(pane)) {
      Object.assign(pane, { keeper: reply.keeper ?? keeper ?? null, asked: false, elsewhere: true });
      pane.chat?.set({ live: false, held: false, elsewhere: true });
      return false;
    }
    // A keeper that has gone ran a chat with nothing left to do: one starts when it is told something.
    if (reply.pane === undefined || !panes.includes(pane)) {
      if (reply.pane !== undefined) paneCall("close", { pane: reply.pane }).catch(() => {});
      pane.asked = false;
      return false;
    }
    Object.assign(pane, { id: reply.pane, keeper: reply.keeper ?? null, born: Date.now(), runs: "chat", ended: false, elsewhere: false });
    pane.chat?.set({ live: true, held: false });
    if (reply.events) hear(pane, reply.events);
    rememberSoon();
    listen(pane);
    return true;
  } catch (error) {
    complain(error as Error);
    pane.asked = false;
    return false;
  }
}

/** Passes on what a chat's agent tells, and marks the tab by it: at work, waiting for the person, or done. */
function hear(pane: TermPane, events: NonNullable<PaneReply["events"]>) {
  // A chat still on its way takes it once it is there.
  if (pane.chat) pane.chat.tell(events);
  else (pane.early ??= []).push(...events);
  for (const event of events) {
    // What the agent says of itself is no work.
    if (event.event === "facts") continue;
    if (event.event === "ask") pane.status.take(`state=blocked:kind=${event.ask === "question" ? "question" : "permission"}`);
    else if (event.event === "turn") {
      pane.status.take(`state=${event.failed ? "error" : "done"}`);
      pane.fresh = !seen(pane);
    } else if (pane.status.now?.state !== "blocked") pane.status.take("state=working");
  }
  if (events.length) pane.heard = Date.now();
  tick();
  handOn(pane);
}

/** Follows a chat's agent until it ends or the tab lets it go. The tab stays, and reads the record again. */
export async function listen(pane: TermPane) {
  const id = pane.id;
  while (panes.includes(pane) && pane.id === id) {
    const reply = await paneCall("read", { pane: id }).catch(() => null);
    if (!reply || pane.id !== id) return;
    // A new session goes by the ID its agent chose, from the moment it chose it.
    if (reply.session) {
      pane.key = keyOf(reply.session);
      rememberSoon();
    }
    if (reply.events) hear(pane, reply.events);
    if (reply.exited) {
      letGo(pane, reply.note ?? "");
      rememberSoon();
      tick();
      return handOn(pane);
    }
  }
}

/** Tells a chat's agent what was typed, with the pictures attached, starting the agent if the tab runs none. */
async function say(pane: TermPane, text: string, pictures: Picture[]) {
  if (!(await converse(pane))) return pane.chat?.set({ live: false, held: pane.runs === "terminal", said: "The agent did not start." });
  pane.status.take("state=working");
  tick();
  // A send the agent cannot take ends its turn at once.
  paneCall("send", { pane: pane.id, text, pictures }).then((reply) => reply.events?.length && hear(pane, reply.events), complain);
}

function answerAsk(pane: TermPane, ask: string, answer: ChatAnswer) {
  pane.status.take("state=working");
  tick();
  paneCall("answer", { pane: pane.id, ask, ...answer }).catch(complain);
}

/** Runs a chat's shell block in a shell that waits in the session's folder, opening one below the chat if none does. */
async function runBeside(chat: TermPane, code: string) {
  const folder = sessionByKey(chat.key)?.folder ?? chat.folder;
  let open: TermPane | undefined;
  // A chat on a host runs its blocks in a shell there.
  for (const pane of panes as TermPane[]) {
    if (folder && pane.shell && pane.id !== null && pane.host === chat.host && (await waitsIn(pane, folder))) {
      open = pane;
      break;
    }
  }
  const shell = open ?? (await openShell(folder, "column", undefined, chat.host));
  if (!shell || shell.id === null) return;
  if (open) showPane(open);
  const typed = code.trim().split("\n").join("\r");
  paneCall("write", { pane: shell.id, data: `${typed}\r` }).catch(complain);
  shell.face.focus();
}

/** Whether the shell `pane` waits at its prompt in `folder`: one on this Mac as the core finds it now, one on a host as far as its output tells. */
async function waitsIn(pane: TermPane, folder: string) {
  if (pane.host) return moodOf(pane, Date.now()) !== "active" && pane.term.buffer.active.type === "normal" && shortPath(pane.where ?? pane.folder ?? "") === shortPath(folder);
  return Boolean((await paneCall("waits", { pane: pane.id, folder }).catch(() => null))?.prompt);
}

/** Puts the files a chat's agent changed back as they were before the row `row`, starting the agent if the tab runs none. */
async function restoreFiles(pane: TermPane, row: string) {
  if (!(await converse(pane))) return;
  paneCall("restore", { pane: pane.id, row }).catch(complain);
}

/**
 * The session `pane` runs. One begun there is asked for again: since the last
 * snapshot its agent may have stored it, or the core let it go with its
 * program. Null while a process is asked for already: it is asked at once, so
 * a face wanted meanwhile waits its turn.
 */
async function askListed(pane: TermPane) {
  if (pane.asked) return null;
  pane.asked = true;
  if (pane.begun) await run("snapshot");
  pane.asked = false;
  return sessionByKey(pane.key);
}
