// Searching the sessions: by title, folder or agent at once, and by what was
// said in them once the core answers.

import { el } from "../shared/dom";
import type { Hit, SessionKey } from "../shared/types";
import { agentName } from "./icons";
import type { Listed } from "./list";
import { send } from "./requests";
import { keyOf } from "./state";

/** The sessions in which a phrase was said, as the core last answered: the phrase, to a session's key, to where it was said. */
const said = new Map<string, Map<string, Hit>>();
const SEEK = 200; // Milliseconds a search waits for typing to pause before it asks.
let seeking = 0; // The search that waits for typing to pause.
export const phraseOf = (query: string) => query.trim().toLowerCase();
/** Where a search's phrase was said in a session, if it was. */
export const hitOf = (session: Partial<SessionKey>, query: string) => said.get(phraseOf(query))?.get(keyOf(session));
/** Whether a search keeps a session: by its title, folder or agent, or by what was said in it. */
export const matches = (session: Listed, query: string) =>
  `${session.title}\n${session.folder ?? ""}\n${agentName(session) ?? ""}`.toLowerCase().includes(phraseOf(query)) || Boolean(hitOf(session, query));

/**
 * Asks in which sessions a search's phrase was said, once typing pauses, and
 * draws again when the answer comes. Titles match at once, without waiting.
 */
export function seek(query: string, draw: () => void) {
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
export function beginSearch() {
  said.clear();
  send("search", { text: "" }).catch(() => {});
}

/** The place a phrase was said, with the phrase marked. `lead` bounds the characters shown before it, so it stays in sight in a narrow row. */
export function saidLine(hit: Hit, lead = Infinity) {
  const before = [...hit.before];
  const cut = before.length > lead ? `…${before.slice(-lead).join("").trimStart()}` : hit.before;
  const line = el("span", { className: "said" }, cut, el("mark", { textContent: hit.found }), hit.after);
  line.title = `Said ${hit.count === 1 ? "once" : `${hit.count} times`}: ${hit.before}${hit.found}${hit.after}`;
  return line;
}
