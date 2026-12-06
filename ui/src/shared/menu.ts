// Small menus: one opens under what was clicked, or at a point, takes the
// keys while open, and gives them back when it closes.

import { el } from "./dom";

let shut: (() => void) | null = null; // Closes the menu that is open, and lets go of the keys it took.
/** Closes the menu that is open, if one is. */
export const closeMenu = () => shut?.();

/**
 * Opens a small menu under `anchor`, or at a point, with `items`, in place
 * of one that is open. The keys go to its first item, and back where they
 * were when it closes on a choice, a click elsewhere or Escape.
 */
export function menu(anchor: HTMLElement, items: (HTMLElement | null)[], point?: { x: number; y: number }) {
  shut?.();
  const before = document.activeElement as HTMLElement | null;
  const box = el("div", { className: "side-menu menu", role: "menu" }, ...items.filter((item): item is HTMLElement => item !== null));
  document.body.append(box);
  const at = anchor.getBoundingClientRect();
  const [left, top] = point ? [point.x, point.y] : [at.left, at.bottom + 4];
  box.style.left = `${Math.max(8, Math.min(left, innerWidth - box.offsetWidth - 8))}px`;
  box.style.top = `${Math.max(8, Math.min(top, innerHeight - box.offsetHeight - 8))}px`;
  const close = (event?: Event) => {
    if (event && box.contains(event.target as Node) && !(event.target as HTMLElement).closest("[role^=menuitem]")) return;
    box.remove();
    document.removeEventListener("pointerdown", away, true);
    document.removeEventListener("keydown", keys, true);
    shut = null;
    before?.focus?.();
  };
  shut = () => close();
  const away = (event: Event) => !box.contains(event.target as Node) && event.target !== anchor && close();
  const keys = (event: KeyboardEvent) => {
    const choices = [...box.querySelectorAll<HTMLElement>("[role^=menuitem]")];
    const at = choices.indexOf(document.activeElement as HTMLElement);
    if (event.key === "Escape") close();
    else if (event.key === "ArrowDown" || event.key === "ArrowUp") choices[(at + (event.key === "ArrowDown" ? 1 : choices.length - 1)) % choices.length]?.focus();
    else return;
    event.preventDefault();
    event.stopPropagation();
  };
  box.addEventListener("click", close);
  box.querySelector<HTMLElement>("[role^=menuitem]")?.focus();
  setTimeout(() => {
    // One that closed already takes nothing.
    if (!box.isConnected) return;
    document.addEventListener("pointerdown", away, true);
    document.addEventListener("keydown", keys, true);
  });
  return box;
}

/** A menu item: a choice, checked when `on`, after its `mark` if it has one. */
export function menuItem(label: string, act: () => unknown, options: { on?: boolean; hint?: string; title?: string; mark?: Element } = {}) {
  const item = el("button", { type: "button", className: "item", title: options.title ?? "" });
  item.setAttribute("role", options.on === undefined ? "menuitem" : "menuitemcheckbox");
  if (options.on !== undefined) item.setAttribute("aria-checked", String(options.on));
  item.append(el("span", { className: "menu-check", textContent: options.on ? "✓" : "" }));
  if (options.mark) item.append(options.mark);
  item.append(el("span", { className: "label", textContent: label }));
  if (options.hint) item.append(el("span", { className: "hint", textContent: options.hint }));
  item.addEventListener("click", () => act());
  return item;
}

export const menuHeading = (text: string) => el("div", { className: "heading", textContent: text });
/** A line between two groups of a menu's items. */
export const menuRule = () => el("hr");
