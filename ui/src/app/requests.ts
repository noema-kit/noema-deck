// Requests to the core: through Tauri in the desktop window, or over HTTP to
// `noema-deck-cli serve` in a browser.

import type { PaneReply } from "../shared/types";
import { complain } from "./toast";

/** Tauri's interface, in the desktop window only. */
export const tauri = window.__TAURI__;

/**
 * Sends one request down a route: "map" for domains and sessions, "pane" for a
 * terminal, "chat" for a session's record, "files" for a folder's files,
 * "hosts" for the machines reached over SSH, "usage" for the tokens the agents
 * used, "limits" for how much of each plan is used, "search" for the sessions
 * in which a phrase was said, "monitor" for what the machine is doing, "fonts"
 * for the installed typefaces.
 */
export async function send<Reply = unknown>(route: string, request: unknown): Promise<Reply> {
  if (tauri) {
    try {
      return await tauri.core.invoke<Reply>(route, { request });
    } catch (error) {
      throw new Error(String(error));
    }
  }
  const response = await fetch(`/${route}`, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(request),
  });
  const body = await response.json();
  if (!response.ok) throw new Error(body.error);
  return body;
}

export const paneCall = (command: string, args: object) => send<PaneReply>("pane", { command, args });
/** Shows a file or a folder in the Finder, or opens an address in the browser. */
export const showOutside = (path: string) => send("files", { command: "outside", args: { path } }).catch(complain);
