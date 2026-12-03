// Web: the pages the active pane serves, in the side panel. The core finds
// the ports that the pane's process, and what it started, listen on; a page
// on this Mac shows in a frame, and any other address opens in the browser.

import { $, button } from "../shared/dom";

/** What the side panel lends this part. */
interface WebLent {
  /** The ports the active pane serves, lowest first. */
  served(): Promise<number[]>;
  /** Opens an address in the browser. */
  outside(address: string): unknown;
}

let lent: WebLent;
let ports: number[] = [];

const frame = () => $("web-frame");

/** An address as typed, written out whole: a port alone is one on this Mac. */
function whole(typed: string): URL | null {
  const text = typed.trim();
  if (!text) return null;
  // A scheme is one before `//`, so `localhost:5173` is an address on this Mac.
  const written = /^\d+$/.test(text) ? `http://localhost:${text}` : /^[a-z][a-z\d+.-]*:\/\//i.test(text) ? text : `http://${text}`;
  try {
    return new URL(written);
  } catch {
    return null;
  }
}

/** Whether `address` is a page served on this Mac, which the Web section shows. */
export function isLocal(address: string) {
  const url = whole(address);
  return Boolean(url && /^https?:$/.test(url.protocol) && ["localhost", "127.0.0.1", "[::1]", "0.0.0.0"].includes(url.hostname));
}

/** Shows the page at `address`. */
export function showPage(address: string) {
  const url = whole(address);
  if (!url) return;
  if (!isLocal(url.href)) return void lent.outside(url.href);
  frame().classList.remove("loaded");
  frame().src = url.href;
  $("web-address").value = url.href.replace(/^http:\/\//, "").replace(/\/$/, "");
  draw();
}

/** Asks which ports the active pane serves, and shows the first while no page shows. */
export async function refreshWeb() {
  ports = await lent.served().catch(() => []);
  if (!frame().getAttribute("src") && ports.length) return showPage(String(ports[0]));
  draw();
}

function draw() {
  const shown = frame().getAttribute("src");
  const port = shown ? new URL(shown).port : null;
  const chips = ports.map((served) => {
    const chip = button("port", `localhost:${served}`, `Show localhost:${served}`, () => showPage(String(served)));
    chip.removeAttribute("title");
    chip.classList.toggle("on", String(served) === port);
    return chip;
  });
  $("web-served").replaceChildren(...chips);
  $("web-served").hidden = !chips.length;
  frame().hidden = !shown;
  $("web-empty").hidden = Boolean(shown);
}

export function setupWeb(lend: WebLent) {
  lent = lend;
  frame().addEventListener("load", () => frame().classList.add("loaded"));
  $("web-form").addEventListener("submit", (event) => {
    event.preventDefault();
    showPage($("web-address").value);
  });
  $("web-again").addEventListener("click", () => {
    const shown = frame().getAttribute("src");
    if (shown) frame().src = shown;
  });
  $("web-outside").addEventListener("click", () => {
    const shown = frame().getAttribute("src");
    if (shown) lent.outside(shown);
  });
  draw();
}
