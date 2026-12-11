// Takes the README's screenshots: drives a headless Chrome over the DevTools
// protocol through ADE's own interface, served from the made-up world.
// Usage: shoot.mjs DEBUG_PORT PAGE_URL FOLDER
import { writeFileSync } from "node:fs";

const [debug, page, out] = process.argv.slice(2);
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

const target = await (await fetch(`http://127.0.0.1:${debug}/json/new?${page}`, { method: "PUT" })).json();
const socket = new WebSocket(target.webSocketDebuggerUrl);
await new Promise((resolve) => (socket.onopen = resolve));
let last = 0;
const waiting = new Map();
socket.onmessage = (event) => {
  const message = JSON.parse(event.data);
  waiting.get(message.id)?.(message);
  waiting.delete(message.id);
};
const call = (method, params = {}) =>
  new Promise((resolve) => {
    waiting.set(++last, resolve);
    socket.send(JSON.stringify({ id: last, method, params }));
  });
async function run(source) {
  const { result } = await call("Runtime.evaluate", { expression: `(async () => { ${source} })()`, awaitPromise: true, returnByValue: true });
  if (result.exceptionDetails) throw new Error(JSON.stringify(result.exceptionDetails));
  return result.result.value;
}
async function shot(name) {
  await sleep(700);
  // Clicks made by the script leave a focus ring a person's would not.
  await run(`if (!document.activeElement?.closest('.pane')) document.activeElement?.blur();`);
  const { result } = await call("Page.captureScreenshot", { format: "jpeg", quality: 92 });
  writeFileSync(`${out}/${name}.jpg`, Buffer.from(result.data, "base64"));
  console.log("took", name);
}

// What the composer shows Claude Code ran with, as the agent told it last.
const choices = (pairs) => pairs.map(([value, label]) => ({ value, label, detail: "" }));
const SETTINGS = [
  { name: "model", label: "Model", now: "opus", choices: choices([["opus", "Opus 5.5"], ["sonnet", "Sonnet 5.5"]]) },
  { name: "effort", label: "Effort", now: "high", choices: choices([["medium", "Medium"], ["high", "High"]]) },
  { name: "mode", label: "Mode", now: "default", choices: choices([["default", "Ask before edits"], ["acceptEdits", "Edit automatically"]]) },
];

// In front, as a page out of sight gets no frames and slow timers.
await call("Page.bringToFront");
await call("Emulation.setDeviceMetricsOverride", { width: 1280, height: 800, deviceScaleFactor: 2, mobile: false });
await call("Page.navigate", { url: page });
await sleep(2500);

// Helpers inside the page.
await run(`
  const { app } = await adeTest();
  const $ = (id) => document.getElementById(id);
  const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
  app.map.still = true;
  window.ade = {
    app, $, wait,
    async look(theme, mode, page) {
      $("show-settings").click(); await wait(300);
      $("theme-choice").querySelector('[data-theme="' + theme + '"]').click(); await wait(500);
      if (mode) { $("mode-choice").querySelector('[data-mode="' + mode + '"]').click(); await wait(500); }
      if (page) { $("settings-nav").querySelector('[data-page="' + page + '"]').click(); await wait(900); }
      else { $("close-settings").click(); await wait(300); }
    },
    row: (name) => [...document.querySelectorAll("#tree .node.domain")].find((node) => node.querySelector(".title")?.textContent === name),
    async unfold(...names) { for (const name of names) { const row = ade.row(name); if (row.getAttribute("aria-expanded") === "false") row.click(); await wait(150); } },
    async fit() { app.map.fit(app.state.listed ? app.state.widths.list : 0, innerWidth - ($("panel").hidden ? 0 : app.state.widths.panel)); await wait(400); },
    async type(pane, text) { await app.send("pane", { command: "write", args: { pane: pane.id, data: text } }); },
  };
`);

for (const mode of ["light", "dark"]) {
  // The map, the tree and a domain's sessions.
  await run(`
    await ade.look("noema", "${mode}");
    ade.app.show("map");
    await ade.unfold("System", "Operating system", "Kernel");
    ade.row("Kernel").querySelector('[title="Show on the map"]').click(); await ade.wait(400);
    await ade.fit();
  `);
  await shot(`map-${mode}`);

  // Usage and the profile, in Settings.
  await run(`
    await ade.look("noema", "${mode}", "usage");
    [...document.querySelectorAll("#usage-tabs button")].find((button) => button.textContent === "Analytics").click();
    await ade.wait(900);
  `);
  await shot(`usage-${mode}`);
  await run(`ade.$("settings-nav").querySelector('[data-page="profile"]').click(); await ade.wait(900);`);
  await shot(`profile-${mode}`);

  // Tiled terminals: an editor, the history and the files.
  await run(`
    ade.$("close-settings").click(); await ade.wait(200);
    for (const pane of [...ade.app.panes]) pane.tab.querySelector(".close").click();
    await ade.wait(400);
    // The panes are laid out first, and each is typed in once its prompt shows.
    ade.$("new-shell").click(); await ade.wait(1200);
    ade.app.panes[0].tab.closest(".group").querySelector('[title^="Split right"]').click(); await ade.wait(1200);
    ade.app.panes[1].tab.closest(".group").querySelector('[title^="Split down"]').click(); await ade.wait(1200);
    const [editor, history, files] = ade.app.panes;
    const ready = (pane) => pane.id !== null && pane.term.buffer.active.getLine(pane.term.buffer.active.cursorY)?.translateToString().includes("❯");
    for (let tries = 0; tries < 100 && ![editor, history, files].every(ready); tries++) await ade.wait(100);
    await ade.type(editor, "cd ~/code/kernel && clear && vim -u NONE -c 'syntax on' -c 'set number tabstop=4 nowrap laststatus=0' mm/fault.c\\r");
    await ade.type(history, "cd ~/code/kernel && clear && git log --oneline --graph -n 9\\r");
    await ade.type(files, "cd ~/code/kernel && clear && wc -l mm/* Makefile\\r");
    await ade.wait(1500);
    editor.term.focus();
  `);
  await shot(`terminal-${mode}`);
  await run(`for (const pane of [...ade.app.panes]) pane.tab.querySelector(".close").click(); await ade.wait(400);`);

  // A session as a chat, beside the changes its agent made. The stand-in
  // agent tells nothing, so the composer names what Claude Code last started with.
  await run(`
    localStorage.setItem("noema-deck-settings-Claude Code", JSON.stringify(${JSON.stringify(SETTINGS)}));
    await ade.unfold("System", "Operating system", "Kernel");
    const row = [...document.querySelectorAll("#tree .node")].find((node) => node.querySelector(".title")?.textContent === "Trace a page fault through the kernel");
    row.querySelector('[aria-label="Read as a chat"]').click();
    for (let tries = 0; tries < 60 && !document.querySelector(".pane:not([hidden]) .chat .reply"); tries++) await ade.wait(100);
    ade.$("toggle-list").click(); await ade.wait(400);
    document.querySelector('.window-tools [aria-label="Changes"]').click();
    for (let tries = 0; tries < 60 && !document.querySelector("#changes-list .change-head"); tries++) await ade.wait(100);
    await ade.wait(800);
  `);
  await shot(`chat-${mode}`);
  await run(`
    ade.$("changes-close").click();
    ade.$("toggle-list").click();
    for (const pane of [...ade.app.panes]) pane.tab.querySelector(".close").click();
    await ade.wait(400);
  `);
}

// Galaxy.
await run(`
  await ade.look("galaxy");
  ade.app.show("map");
  ade.$("close-panel").click(); await ade.wait(300);
  await ade.fit();
  await ade.wait(3000); // The gas is painted between frames and then fades in.
`);
await shot("galaxy");
socket.close();
