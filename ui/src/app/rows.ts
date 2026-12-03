// What the rows of the session list, the domain panel and the history picker
// share: a list whose rows stay in place, ages and chips, a click told from a
// double click, and a title renamed where it is.

import { $, el, targetOf } from "../shared/dom";
import type { DomainId, MissingSession, Session } from "../shared/types";
import { carried } from "./carry";
import { renderList } from "./list";
import { renderPanel } from "./panel";
import { domainById } from "./state";

/** A row of a list that `fillRows` keeps: what it shows, and how it is brought up to date. */
export type Row = HTMLElement & { shows?: string; mark?: () => void };
export type Wanted = [shows: string, make: () => Row];

const CLICK = 220; // Milliseconds a click on a session waits, in case it is the first of a double click.

export function ago(seconds: number) {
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
export function fillRows(list: HTMLElement, wanted: Wanted[]) {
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
export const shownOf = (session: Session | MissingSession, ...more: unknown[]) => JSON.stringify([session, session.domains.map((id) => domainById(id)?.name), ...more]);

/** Acts on a click after a moment, unless a second click makes it a double click. */
export function clicks(node: HTMLElement, once: () => void, twice: () => void) {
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
export const typingIn = (part: string) => Boolean($(part).querySelector("input.rename"));

/** Turns a title into a box for a new name, given to `apply`. Enter or leaving the box keeps it, Escape puts the old one back. */
export function rename(node: HTMLElement, apply: ((title: string) => unknown) | null) {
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
export function chips(session: Session, except?: DomainId) {
  const names = session.domains.filter((id) => id !== except).map((id) => domainById(id)?.name);
  if (!names.length) return null;
  return el("div", { className: "chips" }, ...names.map((name) => el("span", { className: "chip plain", textContent: name })));
}
