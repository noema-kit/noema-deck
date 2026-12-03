// A message shown for a moment, such as why a request failed.

import { $ } from "../shared/dom";

let toasted = 0; // The message on screen, until it is put away.

/** Shows a message for a moment, with `action` offering one step, such as undoing. */
export function toast(message: string, action?: { label: string; act: () => unknown }) {
  const [text, offer] = $("toast").children;
  text.textContent = message;
  offer.hidden = !action;
  if (action) {
    offer.textContent = action.label;
    offer.onclick = () => {
      $("toast").hidden = true;
      action.act();
    };
  }
  $("toast").hidden = false;
  clearTimeout(toasted);
  toasted = setTimeout(() => ($("toast").hidden = true), action ? 8000 : 5000);
}

/** Shows why a request failed. */
export const complain = (error: Error) => toast(error.message);
