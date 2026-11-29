// The page's own elements, and new ones.

/** The elements of `index.html` that are more than a plain one, by ID. */
interface Parts {
  map: HTMLCanvasElement;
  theme: HTMLLinkElement;
  "list-search": HTMLInputElement;
  "process-search": HTMLInputElement;
  "domain-name": HTMLInputElement;
  nested: HTMLInputElement;
  "starter-name": HTMLInputElement;
  "starter-folder": HTMLInputElement;
  "picker-search": HTMLInputElement;
  "terminal-size": HTMLInputElement;
  "line-height": HTMLInputElement;
  "avatar-file": HTMLInputElement;
  "profile-name": HTMLInputElement;
  "font-search": HTMLInputElement;
  "namer-input": HTMLInputElement;
  "starter-domain": HTMLSelectElement;
  "usage-agent": HTMLSelectElement;
  "picker-add": HTMLButtonElement;
  "limits-again": HTMLButtonElement;
  starter: HTMLFormElement;
  namer: HTMLFormElement;
  "monitor-panes": HTMLTableElement;
  "monitor-processes": HTMLTableElement;
  "usage-top": HTMLTableElement;
}

/** A part of the page. What it holds is taken as HTML's own elements, which all but its icons are. */
export interface Part extends HTMLElement {
  readonly children: HTMLCollectionOf<HTMLElement>;
}

/** The element of `index.html` with an ID, which the page always has. */
export function $<K extends keyof Parts>(id: K): Parts[K];
export function $(id: string): Part;
export function $(id: string) {
  return document.getElementById(id)!;
}

/** The element an event happened on. One heard on the window may have happened on the document, which is no element. */
export const targetOf = (event: Event) => event.target as HTMLElement;

/** What an element can hold. Nothing, and text of no length, is left out. */
export type Child = Node | string | false | null | undefined;

/** A new element with `props` set on it, holding `children`. */
export function el<K extends keyof HTMLElementTagNameMap>(tag: K, props: Partial<HTMLElementTagNameMap[K]> = {}, ...children: Child[]): HTMLElementTagNameMap[K] {
  const node = Object.assign(document.createElement(tag), props);
  node.append(...(children.filter(Boolean) as (Node | string)[]));
  return node;
}
