import { globSync, readFileSync } from "node:fs";
import { defineConfig, type Plugin } from "vite";

/**
 * Files that reach the page as written, at the addresses `index.html` and
 * `boot.js` name. The style sheets are xterm.js's, from its package, and each
 * theme's, with the pictures it draws on: the page links them in order, so
 * Deck's own sheet follows xterm.js's and a theme's follows both. The licences
 * are xterm.js's, whose notices the built script no longer carries.
 */
function kept(): Plugin {
  return {
    name: "deck-kept",
    generateBundle() {
      const files = [
        ["xterm.css", "node_modules/@xterm/xterm/css/xterm.css"],
        ...globSync("themes/*/*.{css,svg}").map((file) => [file, file]),
        ...globSync("node_modules/@xterm/*/LICENSE").map((file) => [`licenses/${file.split("/")[2].replace(/^addon/, "xterm-addon")}.txt`, file]),
      ];
      for (const [fileName, from] of files) this.emitFile({ type: "asset", fileName, source: readFileSync(from) });
    },
  };
}

export default defineConfig({
  plugins: [kept()],
  build: {
    target: "esnext", // The page runs as written, in the system's WebKit or a current browser.
    modulePreload: { polyfill: false },
    // xterm.js is most of one chunk, and Mermaid's layout engine another that loads with a diagram; both come from the app itself.
    chunkSizeWarningLimit: 1600,
  },
});
