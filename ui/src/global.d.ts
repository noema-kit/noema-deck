// What the page finds on `window` that none of its own modules gives it.

interface Window {
  /** Tauri's interface, in the desktop window only. */
  __TAURI__?: {
    core: { invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> };
    app: { getVersion(): Promise<string> };
    event: { listen<T>(name: string, heard: (event: { payload: T }) => void): Promise<() => void> };
    webview: {
      getCurrentWebview(): {
        setZoom(level: number): Promise<void>;
        onDragDropEvent(heard: (event: { payload: { type: string; paths: string[]; position: { x: number; y: number } } }) => void): Promise<() => void>;
      };
    };
  };
  /** Loads the self-test, which also hands the page to the screenshot script. */
  deckTest(): Promise<typeof import("./test/selftest")>;
}
