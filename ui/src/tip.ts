// Tooltips: what a control does, and its shortcut, on a small card beside it.
// In the desktop window WebKit shows an element's own title late and far from
// the pointer, so Deck shows titles itself. A title leaves its element only
// while the card stands in for it, so whatever reads titles still finds them.

import { $, targetOf } from "./dom";

const REST = 500; // Milliseconds the pointer rests on a control before its card shows.
const WARM = 400; // Milliseconds after a card hides in which the next one shows at once.
const GAP = 6; // Pixels between a card and its control, or the window's edge.
// "Map (⌘1)": a label, then the key it is on, as `keys.ts` writes them.
const KEYED = /^([\s\S]*?) \(((?:[⌃⌥⇧⌘]|Ctrl\+|Alt\+|Shift\+)[^()]*)\)$/;

const card = $("tip");
let over: HTMLElement | null = null; // The element whose title the card shows, or is about to.
let spent: HTMLElement | null = null; // The element whose card a press, a key or the wheel put away, until the pointer leaves it.
let timer = 0;
let warm = 0; // Until when the next card shows without waiting.

function hide() {
  clearTimeout(timer);
  if (over) {
    if (!over.hasAttribute("title")) over.setAttribute("title", over.dataset.tip!);
    delete over.dataset.tip;
    over = null;
  }
  if (!card.hidden) warm = performance.now() + WARM;
  card.hidden = true;
}

/** Shows the card for `node`, under it, or above it where the window ends. */
function show(node: HTMLElement) {
  if (!node.isConnected) return hide();
  const [, label, key] = KEYED.exec(node.dataset.tip!) ?? ["", node.dataset.tip!];
  card.replaceChildren(label, ...(key ? [Object.assign(document.createElement("kbd"), { textContent: key })] : []));
  card.hidden = false;
  const box = node.getBoundingClientRect();
  const { width, height } = card.getBoundingClientRect();
  const top = box.bottom + GAP + height <= innerHeight - GAP ? box.bottom + GAP : box.top - GAP - height;
  const left = Math.min(innerWidth - GAP - width, Math.max(GAP, box.left + (box.width - width) / 2));
  Object.assign(card.style, { left: `${left}px`, top: `${Math.max(GAP, top)}px` });
}

document.addEventListener("pointerover", (event) => {
  const node = targetOf(event).closest?.<HTMLElement>("[title], [data-tip]") ?? null;
  if (node === over || (node && node === spent)) return;
  hide();
  spent = null;
  if (!node?.title.trim() || event.pointerType === "touch") return;
  over = node;
  node.dataset.tip = node.title;
  node.removeAttribute("title");
  timer = setTimeout(() => show(node), performance.now() < warm ? 0 : REST);
});

// Pressing, typing or turning the wheel puts the card away, and it stays away
// while the pointer rests on that control. Leaving the window puts it away,
// and so does scrolling what holds the control, but not a terminal printing
// elsewhere, which scrolls all the time.
function dismiss() {
  spent = over;
  hide();
}
for (const type of ["pointerdown", "keydown", "wheel"]) addEventListener(type, dismiss, { capture: true, passive: true });
document.addEventListener("pointerout", (event) => event.relatedTarget || ((spent = null), hide()));
addEventListener("scroll", (event) => over && targetOf(event).contains?.(over) && hide(), { capture: true, passive: true });
addEventListener("blur", hide);
