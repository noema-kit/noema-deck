// Writes made-up agent records for `scripts/perf.sh`: many Claude Code and
// Codex sessions over many folders, a few long chats with the Markdown,
// thinking and tool calls real ones have, and every reply's tokens.
// Usage: node fixture.mjs WORK [SCALE]. SCALE multiplies the counts.

import { mkdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const [work, scaleText = "1"] = process.argv.slice(2);
const scale = Number(scaleText);
const count = (n) => Math.max(1, Math.round(n * scale));

// The same records each run, so runs compare.
let seed = 7;
const random = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);
const pick = (list) => list[Math.floor(random() * list.length)];
const hex = (n, width) => n.toString(16).padStart(width, "0");
const uuid = (kind, n) => `${hex(kind, 8)}-0000-4000-8000-${hex(n, 12)}`;

const WORDS = "the journal replays each record once per mount so a crash leaves the tree whole while the cache holds pages that the writer flushes in order and the reader checks against its log".split(" ");
const sentence = (n = 8 + Math.floor(random() * 16)) => {
  const words = Array.from({ length: n }, () => pick(WORDS));
  return `${words.join(" ").replace(/^./, (c) => c.toUpperCase())}.`;
};
const paragraph = (n = 3) => Array.from({ length: n }, () => sentence()).join(" ");
const code = (lines) => Array.from({ length: lines }, (_, i) => `    let value_${i} = cache.get(${i}).map(|page| page.flush())?;`).join("\n");

/** A reply as agents write them: prose, lists, a table, code and now and then math. */
function reply(turn) {
  const parts = [paragraph(2 + (turn % 3))];
  if (turn % 2 === 0) parts.push(["- First, " + sentence(), "- Then `flush()` " + sentence(), "- Last, " + sentence()].join("\n"));
  if (turn % 3 === 0) parts.push("```rust\nfn replay(log: &Log) -> Result<()> {\n" + code(6 + (turn % 10)) + "\n    Ok(())\n}\n```");
  if (turn % 5 === 0) parts.push("| Step | Cost | Note |\n| --- | ---: | --- |\n" + Array.from({ length: 5 }, (_, i) => `| ${i} | ${i * 12} ms | ${sentence(5)} |`).join("\n"));
  if (turn % 7 === 0) parts.push("The bound is $O(n \\log n)$, and in full:\n\n$$\nT(n) = 2T(n/2) + \\Theta(n)\n$$");
  parts.push(paragraph(1));
  return parts.join("\n\n");
}

const lines = (records) => records.map((record) => JSON.stringify(record)).join("\n") + "\n";
const stamp = (minutes) => new Date(Date.UTC(2026, 10, 1) + minutes * 60000).toISOString();
const now = new Date().toISOString();

// Claude Code: one folder of records per project folder.
const folders = Array.from({ length: count(30) }, (_, i) => join(work, "projects", `project-${i}`, i % 3 ? "src" : ""));
for (const folder of folders) mkdirSync(folder, { recursive: true });
const claudeDir = (folder) => join(work, "claude", "projects", folder.replaceAll("/", "-"));

function claudeSession(n, folder, turns, start) {
  const id = uuid(1, n);
  const records = [{ type: "ai-title", aiTitle: `Session ${n}: ${sentence(4).slice(0, -1)}`, cwd: folder, sessionId: id }];
  let minute = start;
  for (let turn = 0; turn < turns; turn++) {
    const u = `u${turn}`;
    records.push({ type: "user", uuid: u, sessionId: id, cwd: folder, timestamp: stamp(minute++), message: { role: "user", content: sentence() } });
    const message = (content, extra = {}) => ({ type: "assistant", uuid: `a${turn}-${records.length}`, sessionId: id, timestamp: stamp(minute++), ...extra, message: { id: `msg_${n}_${turn}`, model: "claude-opus-5-5", content, usage: { input_tokens: 400, cache_read_input_tokens: 20000 + turn * 50, cache_creation_input_tokens: 300, output_tokens: 600 } } });
    if (turn % 2 === 0) records.push(message([{ type: "thinking", thinking: paragraph(2) }], { thinkingDurationMs: 3000 }));
    if (turn % 3 === 1) {
      const tool = `toolu_${n}_${turn}`;
      records.push(message([{ type: "tool_use", id: tool, name: "Read", input: { file_path: join(folder, `file-${turn}.rs`) } }]));
      records.push({ type: "user", uuid: `r${turn}`, sessionId: id, timestamp: stamp(minute++), message: { role: "user", content: [{ type: "tool_result", tool_use_id: tool, content: code(40) }] } });
    }
    if (turn % 4 === 2) {
      const tool = `toolb_${n}_${turn}`;
      records.push(message([{ type: "tool_use", id: tool, name: "Bash", input: { command: "cargo test --quiet", description: "Run the tests" } }]));
      records.push({ type: "user", uuid: `b${turn}`, sessionId: id, timestamp: stamp(minute++), message: { role: "user", content: [{ type: "tool_result", tool_use_id: tool, content: `running 42 tests\n${"test replay ... ok\n".repeat(42)}` }] } });
    }
    records.push({ ...message([{ type: "text", text: reply(turn) }]), timestamp: turn === turns - 1 ? now : stamp(minute++) });
  }
  const dir = claudeDir(folder);
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, `${id}.jsonl`), lines(records));
}

const claudeLong = [count(400), count(120), count(60)];
const claudeCount = count(500);
for (let n = 0; n < claudeCount; n++) claudeSession(n, folders[n % folders.length], claudeLong[n] ?? 2 + (n % 40), n * 30);

// Codex: rollouts by day, each turn as its app server keeps items.
function codexSession(n, folder, turns, start) {
  const id = `01a20000-0000-7000-8000-${hex(n, 12)}`;
  const day = new Date(Date.UTC(2026, 10, 1) + start * 60000);
  const dir = join(work, "codex", "sessions", String(day.getUTCFullYear()), String(day.getUTCMonth() + 1).padStart(2, "0"), String(day.getUTCDate()).padStart(2, "0"));
  mkdirSync(dir, { recursive: true });
  const records = [
    { type: "session_meta", payload: { id, cwd: folder, source: "cli" } },
    { type: "response_item", payload: { type: "message", role: "user", content: [{ type: "input_text", text: `Codex ${n}: ${sentence(5)}` }] } },
  ];
  let ms = Date.UTC(2026, 10, 1) + start * 60000;
  const item = (body) => ({ type: "event_msg", payload: { type: "item_completed", started_at_ms: ms, completed_at_ms: (ms += 1500), item: body } });
  for (let turn = 0; turn < turns; turn++) {
    records.push(item({ type: "UserMessage", id: `u${turn}`, content: [{ type: "text", text: sentence() }] }));
    records.push(item({ type: "Reasoning", id: `r${turn}`, summary_text: [`**Checking the cache**\n\n${paragraph(1)}`], raw_content: [] }));
    if (turn % 2) records.push(item({ type: "CommandExecution", id: `c${turn}`, command: ["/bin/zsh", "-lc", "rg flush"], cwd: `file://${folder}`, parsed_cmd: [{ type: "search", cmd: "rg flush", query: "flush" }], status: "completed", aggregated_output: code(20), exit_code: 0 }));
    records.push(item({ type: "AgentMessage", id: `m${turn}`, content: [{ type: "Text", text: reply(turn) }], phase: "final_answer" }));
    const used = { input_tokens: 20000, cached_input_tokens: 18000, output_tokens: 700, total_tokens: 20700 };
    records.push({ timestamp: turn === turns - 1 ? now : new Date(ms).toISOString(), type: "event_msg", payload: { type: "token_count", info: { total_token_usage: used, last_token_usage: used }, rate_limits: { primary: { used_percent: 25, window_minutes: 10080, resets_at: 4102444800 }, secondary: null } } });
    records.push({ type: "event_msg", payload: { type: "task_complete", turn_id: `t${turn}`, duration_ms: 5000 } });
  }
  writeFileSync(join(dir, `rollout-${day.toISOString().slice(0, 19).replaceAll(":", "-")}-${id}.jsonl`), lines(records));
}

const codexLong = [count(150)];
const codexCount = count(250);
for (let n = 0; n < codexCount; n++) codexSession(n, folders[(n * 7) % folders.length], codexLong[n] ?? 1 + (n % 8), n * 45);

console.log(`${claudeCount} Claude Code and ${codexCount} Codex sessions in ${folders.length} folders`);
