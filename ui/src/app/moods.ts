// How each open pane is doing: active, blocked, ready, quiet or ended, as its
// marks in the lists and on its tab show, and the news told of it while Deck
// is away.

import { $ } from "../shared/dom";
import type { DomainId } from "../shared/types";
import { waits } from "../terminal/status";
import { tauri } from "./requests";
import { choices, map, type Pane, panes, sessionByKey, shown, state, timing } from "./state";

/** Whether a pane is where the person can see it. */
export const seen = (pane: Pane) => state.view === "shell" && shown.includes(pane) && document.hasFocus();

/**
 * How an open pane is doing. A program that reports its state is taken at
 * its word: active while it works, blocked while it waits for the person,
 * and ready once it finished out of sight. Of one that reports nothing Deck
 * knows only its output: active while it prints, and ready when it fell
 * quiet after output nobody saw.
 */
export function moodOf(pane: Pane, now: number) {
  if (pane.ended) return "ended";
  const said = pane.status.now?.state;
  if (said === "blocked") return "blocked";
  if (said) return said === "working" ? "active" : said !== "idle" && pane.fresh ? "ready" : "quiet";
  return now - pane.heard < timing.quiet ? "active" : pane.unseen ? "ready" : "quiet";
}

/**
 * Tells the system that an agent which says what it does waits for the
 * person, or finished, while Deck is away: in the background, or hidden.
 */
function news(pane: Pane, mood: "blocked" | "ready") {
  if (choices.notifies !== "on" || (document.hasFocus() && !document.hidden)) return;
  const title = pane.title.textContent || "Noema Deck";
  const body = mood === "blocked" ? waits(pane.status.now!) : pane.status.now?.state === "error" ? "Failed" : "Finished";
  // The window tells the system itself; a browser, once the person allowed it.
  if (tauri) tauri.core.invoke("notify", { title, body }).catch(() => {});
  else if (window.Notification?.permission === "granted") new Notification(title, { body, tag: String(pane.serial) });
}

/** Marks each open session as active, blocked, ready, quiet or ended. */
export function tick() {
  const now = Date.now();
  const moods = new Set();
  const live: DomainId[] = []; // Domains holding a session at work just now.
  for (const pane of panes) {
    if (seen(pane)) pane.unseen = pane.fresh = false;
    const mood = moodOf(pane, now);
    if (mood !== pane.told && (mood === "blocked" || mood === "ready") && pane.status.now) news(pane, mood);
    pane.told = mood;
    moods.add(mood);
    const waiting = mood === "blocked" ? waits(pane.status.now!) : "";
    for (const dot of pane.dots) {
      dot.className = `dot ${mood}`;
      dot.parentElement!.title = waiting || (pane.away ? "Running in the background" : "");
    }
    // Its tab says the same.
    pane.mood.className = `dot ${mood}`;
    if (mood === "active") live.push(...(sessionByKey(pane.key)?.domains ?? []));
  }
  // The terminal's button says that a session waits, else that one finished out of sight.
  $("show-shell").classList.toggle("blocked", moods.has("blocked"));
  $("show-shell").classList.toggle("ready", moods.has("ready") && !moods.has("blocked"));
  map.light(live);
}

setInterval(tick, 1000);
