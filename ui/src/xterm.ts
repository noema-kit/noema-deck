// The parts of xterm.js that Deck reaches and xterm.js does not publish. Their
// names are those of the versions `package.json` pins, so run the self-test
// after moving to others: it drives every one of them. Where Deck can do
// without a part, it still checks that the part is there, so another version
// does less rather than break.

import type { ILink, ILinkProvider, Terminal } from "@xterm/xterm";

/** How xterm.js reads what an input method types. */
export interface CompositionHelper {
  _isComposing: boolean;
  _dataAlreadySent: string;
  _handleAnyTextareaChanges(...args: unknown[]): void;
  _finalizeComposition(...args: unknown[]): void;
}

interface Core {
  screenElement: HTMLElement;
  /** Whether a key is down that has not been let go. */
  _keyDownSeen: boolean;
  _compositionHelper?: CompositionHelper;
  coreService: {
    triggerDataEvent(data: string, wasUserInput: boolean): void;
    /** The keys a program asked to be told of in full, by the kitty keyboard protocol. */
    kittyKeyboard?: { flags: number };
  };
  _renderService?: {
    dimensions?: { css?: { cell?: { width: number; height: number } } };
    /** Draws the rows now when `sync`, else at the next frame. */
    refreshRows(start: number, end: number, sync?: boolean): void;
    /** Every drawing, even the one a change of size makes, which the terminal's own event leaves out. */
    onRender(listener: () => void): { dispose(): void };
  };
  /** The buffer's own scrolling, which leaves the viewport to follow. */
  _bufferService?: { isUserScrolling: boolean; scrollLines(amount: number): void };
  /** Brings the scrollbar, which a wheel scrolls from, in step with the buffer. */
  _viewport?: { _sync(): void };
  _mouseCoordsService: {
    getMouseReportCoords(event: MouseEvent, screen: HTMLElement): { col: number; row: number; x: number; y: number } | undefined;
    getCoords(event: MouseEvent, screen: HTMLElement, cols: number, rows: number): [number, number] | undefined;
  };
  _mouseService: { _triggerMouseEvent(event: { col: number; row: number; x: number; y: number; button: number; action: number; ctrl: boolean; alt: boolean; shift: boolean }): boolean };
  linkifier?: { currentLink?: { link: ILink } };
  _linkProviderService: { linkProviders: ILinkProvider[] };
}

/** A terminal's inner parts. */
export const coreOf = (term: Terminal) => (term as unknown as { _core: Core })._core;
