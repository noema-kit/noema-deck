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
  "files-filter": HTMLInputElement;
  "connect-input": HTMLInputElement;
  "commands-input": HTMLInputElement;
  "host-name": HTMLInputElement;
  "host-address": HTMLInputElement;
  "host-port": HTMLInputElement;
  "host-folder": HTMLInputElement;
  "host-password": HTMLInputElement;
  "agent-name": HTMLInputElement;
  "agent-command": HTMLInputElement;
  "web-address": HTMLInputElement;
  "web-form": HTMLFormElement;
  "web-frame": HTMLIFrameElement;
  "starter-domain": HTMLSelectElement;
  "starter-host": HTMLSelectElement;
  "usage-agent": HTMLSelectElement;
  "monitor-where": HTMLSelectElement;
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

/** A new SVG element with `attributes` set on it, holding `text` if given. */
export function svg(tag: string, attributes: Record<string, string | number> = {}, text?: string) {
  const made = document.createElementNS("http://www.w3.org/2000/svg", tag);
  for (const [name, value] of Object.entries(attributes)) made.setAttribute(name, String(value));
  if (text !== undefined) made.textContent = text;
  return made;
}

/** Makes `node` hold `children` in place of what it held. */
export function hold(node: Element, ...children: Child[]) {
  node.replaceChildren(...(children.filter(Boolean) as (Node | string)[]));
}

/** A button that does `act` and names it under the pointer, as an icon alone does not. */
export function button(className: string, content: Node | string, label: string, act: (event: MouseEvent) => unknown) {
  const node = el("button", { className, type: "button", title: label }, content);
  node.setAttribute("aria-label", label);
  node.addEventListener("click", (event) => {
    event.stopPropagation();
    act(event);
  });
  return node;
}

/**
 * Keeps a choice about the layout for the next run. The layout still works when it cannot be kept.
 * Keys keep the earlier name's `noema-deck-` prefix, so choices kept before carry over.
 */
export function keep(name: string, value: string | number) {
  try {
    localStorage.setItem(`noema-deck-${name}`, String(value));
  } catch {
    // Nothing to do.
  }
}

export function kept(name: string) {
  try {
    return localStorage.getItem(`noema-deck-${name}`);
  } catch {
    return null;
  }
}

/** Follows the pointer from a press on `handle` until it lets go, calling `move` with each event and `done` at the end. */
export function dragging(handle: HTMLElement, move: (event: PointerEvent) => void, done?: () => void) {
  handle.addEventListener("pointerdown", (event) => {
    if (event.button !== 0) return;
    event.preventDefault();
    handle.setPointerCapture(event.pointerId);
    handle.classList.add("held");
    const held = new AbortController();
    const stop = () => {
      held.abort();
      handle.classList.remove("held");
      done?.();
    };
    handle.addEventListener("pointermove", move, { signal: held.signal });
    handle.addEventListener("pointerup", stop, { signal: held.signal });
    handle.addEventListener("pointercancel", stop, { signal: held.signal });
  });
}

let composed = false; // Whether an input method's composition has just ended.
addEventListener("compositionend", () => ((composed = true), setTimeout(() => (composed = false))), true);

/**
 * Whether a key belongs to what an input method composes. WebKit ends a
 * composition before it hands over the key that ended it, so the Enter that
 * picks a candidate comes with `isComposing` false; it comes right after the
 * composition ends, or under the composing key code.
 */
export const composing = (event: KeyboardEvent) => event.isComposing || composed || event.keyCode === 229;
