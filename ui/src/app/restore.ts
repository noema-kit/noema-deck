// What the next run opens again: the open panes and their tiling, kept in the
// store as they change, and opened again as Deck starts.

import type { Layout } from "../shared/types";
import { converse, showChat } from "./chats";
import { addPane, launch, paneFor } from "./panes";
import { paneCall } from "./requests";
import { run } from "./snapshot";
import { keyOf, panes, refOf, sessionByKey, state, type TermPane } from "./state";
import { follow } from "./terminal";
import { watchTyped } from "./typed";
import { arrange, groups, type Leaf, type Tile, type Tiling } from "./tiling";

/** A group as kept for the next run: its panes by their place among the open ones. */
type Kept = { tabs: number[]; front: number };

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
export function remember() {
  if (!reopened) return;
  const kept = panes.filter((pane) => sessionByKey(pane.key) || pane.shell);
  const open = kept.map((pane) => {
    const session = sessionByKey(pane.key);
    const chat = pane as TermPane;
    const draft = chat.chat ? chat.chat.draft() : chat.draft;
    // A shell that runs an agent typed there is kept as the shell, which its keeper runs.
    const item =
      session && !(pane.shell && chat.runs !== "chat")
        ? { kind: "session", session: refOf(session), ...(chat.reads && { chat: true }), ...((chat.runs === "chat" || (chat.elsewhere && chat.reads)) && { driven: true }), ...(draft && { draft }), ...(pane.shell && { shell: true }) }
        : { kind: "shell", folder: pane.folder, name: pane.name ?? null, ...(pane.host && { host: pane.host }), ...(pane.away && { background: true }) };
    return { ...item, keeper: pane.keeper };
  });
  // A group keeps the tabs that can open again, and goes when none can.
  const save = (group: Leaf): Kept | null => {
    const tabs = group.tabs.filter((pane) => kept.includes(pane));
    const front = tabs.includes(group.front) ? group.front : tabs[0];
    return tabs.length ? { tabs: tabs.map((pane) => kept.indexOf(pane)), front: kept.indexOf(front) } : null;
  };
  const panesNow = { open, layout: retile<Leaf, Kept>(state.layout, (node: Tile) => node.tabs && save(node)) };
  const text = JSON.stringify(panesNow);
  if (text === remembered) return;
  remembered = text;
  run("keep_panes", { panes: panesNow });
}

/** Remembers once a drag has settled, and not on every step of it. */
let remembering = 0; // The remembering that waits for a drag to settle.

export function rememberSoon() {
  clearTimeout(remembering);
  remembering = setTimeout(remember, 300);
}

/** Opens the panes that were open when Deck last stopped, tiled as they were, behind the map. */
export async function reopen() {
  const { open, layout: saved } = state.snapshot.panes;
  const waits: Promise<unknown>[] = []; // The panes being found again, which are asked for before strays are.
  remembered = JSON.stringify(state.snapshot.panes);
  // Each pane keeps its keeper's name while it is found again, which may take
  // a while when another Deck holds it, so what is kept meanwhile still names it.
  const opened = open.map((item) => {
    if (item.kind === "shell") {
      const host = item.host ?? undefined;
      // One in the background runs on, tabless, unless it has ended.
      if (item.background && !item.keeper) return null;
      const pane = Object.assign(addPane(item.name ?? host ?? "Shell", item.folder, null, undefined, host), { shell: true, name: item.name ?? undefined, away: item.background, keeper: item.keeper ?? null });
      if (pane.away) pane.node.remove();
      return { pane, command: "shell", args: { folder: item.folder, keeper: item.keeper, host, kept_only: item.background } };
    }
    const session = sessionByKey(keyOf(item.session));
    if (!session) return null;
    // One typed in a shell goes back to a shell when it ends, a new one in its folder.
    const pane = Object.assign(paneFor(session), { draft: item.draft, shell: item.shell, keeper: item.keeper ?? null });
    if (item.chat) showChat(pane, true);
    // A session at work when Deck quit may still be: its keeper is found
    // again, as its terminal's program or as its chat's. One that was only
    // read has no keeper, and runs nothing now either.
    if (item.driven) waits.push(converse(pane, item.keeper));
    return { pane, command: item.driven || item.shell || (item.chat && !item.keeper) ? null : "open", args: { session: refOf(session), keeper: item.keeper } };
  });
  // Turns the saved layout back into groups, leaving out the panes that could
  // not open. A pane alone, as Deck kept it before it had tabs, is a group of one.
  const restore = ({ tabs, front }: Kept): Leaf | null => {
    const found = tabs.flatMap((at) => opened[at]?.pane ?? []);
    return found.length ? { tabs: found, front: opened[front]?.pane ?? found[0] } : null;
  };
  state.layout = retile<Layout, Leaf>(saved, (node) => (typeof node === "number" ? restore({ tabs: [node], front: node }) : "tabs" in node ? restore(node) : undefined));
  state.active = groups(state.layout)[0]?.front ?? null;
  reopened = true;
  arrange();
  for (const { pane, command, args } of opened.filter((item) => item !== null)) {
    // A shell found again may still run an agent typed there.
    if (command) waits.push(launch(pane, command, args).then((reply) => reply && (follow(pane), watchTyped(pane, "\r"))));
  }
  return Promise.allSettled(waits);
}

/**
 * Finds again the shells whose keepers run on though no pane was kept for
 * them, as when the list of open panes lost one, and puts each in the
 * background, where it can be shown or stopped. A keeper a pane names, open
 * here or held by another Deck, is no stray.
 */
export async function findStrays() {
  const known = [...state.snapshot.panes.open, ...panes].flatMap((item) => item.keeper ?? []);
  const strays = (await paneCall("strays", { known }).catch(() => null))?.strays ?? [];
  for (const { keeper, folder } of strays) {
    const pane = Object.assign(addPane("Shell", folder, null), { shell: true, away: true });
    pane.node.remove();
    launch(pane, "shell", { folder, keeper, kept_only: true }).then((reply) => {
      if (!reply) return;
      follow(pane);
      paneCall("background", { pane: pane.id, on: true }).catch(() => {});
    });
  }
  if (strays.length) rememberSoon();
}
