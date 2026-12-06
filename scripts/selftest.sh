#!/bin/sh
# Runs the interface's self-test. By default `noema-deck-cli serve` serves the
# interface to a headless Chrome, so no window opens; set `CHROME` to pick the
# browser. Pass `window` to run it in the real desktop window instead, or
# `hold` to do that and keep a pane open for fifteen seconds partway through.
# Deck gets a fixture store, three fixture Claude Code sessions, one Codex
# session and one Antigravity conversation, each agent with a reply's tokens
# and its plan's limits, a small folder tree, a small Git repository,
# stand-ins for the agents, a plain shell and an opener for links, so nothing
# of yours is read or changed.
set -eu
cd "$(dirname "$0")/.."
mode=${1:-headless}

work=$(mktemp -d)
# Panes' keepers outlive Deck while their programs have work, and stand-in
# agents that report nothing count as having some for a minute.
trap 'pkill -f -- "--keep $work/" || true; rm -rf "$work"' EXIT

sessions="$work/claude/projects/fixture"
mkdir -p "$sessions"
number=1
for title in Alpha Beta Gamma; do
    printf '{"type":"ai-title","aiTitle":"%s","cwd":"%s"}\n' "$title" "$work" \
        > "$sessions/0000000$number-0000-4000-8000-000000000000.jsonl"
    number=$((number + 1))
done
now=$(date -u +%Y-%m-%dT%H:%M:%SZ)
# Claude Code's last answer to `/usage`: 8% of the session used.
printf '{"cachedUsageUtilization":{"fetchedAtMs":%s000,"utilization":{"limits":[{"kind":"session","percent":8,"resets_at":"2100-01-01T00:00:00Z"}]}}}\n' "$(date +%s)" \
    > "$work/claude/.claude.json"
# A reply in Alpha that took 1,000 tokens.
printf '{"type":"assistant","sessionId":"00000001-0000-4000-8000-000000000000","timestamp":"%s","message":{"id":"msg_1","model":"claude-opus-5-5","stop_reason":"end_turn","usage":{"input_tokens":100,"cache_read_input_tokens":800,"cache_creation_input_tokens":50,"output_tokens":50}}}\n' "$now" \
    >> "$sessions/00000001-0000-4000-8000-000000000000.jsonl"

# A repository for the side panel: a committed note changed since, a
# README, and a new file. Alpha's agent edited the note, as its transcript tells.
mkdir -p "$work/repo"
repo=$(cd "$work/repo" && pwd -P)
git -C "$repo" init -q -b main
printf 'One\nTwo\nThree\n' > "$repo/notes.md"
cat > "$repo/README.md" <<'EOF'
<p align="center"><b>Bold</b></p>
<script>window.ran = true</script>

# Title

- a
- [x] done

| A | B |
| --- | :---: |
| 1 | 2 |

See [the notes](notes.md), [[notes|the same notes]], ==marked== and $x^2$.[^1]

Ran [ -f a ] and [b].

As agents write it, \(y\) and \[z^2\], and [its third line](notes.md:3).

**卷（Volume）**是逻辑文件系统，每个**分区（MP）**负责一段。

> [!tip] Remember
> A callout.

```mermaid
flowchart LR
    A --> B
```

[^1]: A footnote.
EOF
printf '\nAs Antigravity links a file, [by its URL](file://%s/new.md).\n' "$repo" >> "$repo/README.md"
git -C "$repo" add notes.md README.md
git -C "$repo" -c user.name=Deck -c user.email=deck@example.com -c commit.gpgSign=false \
    -c core.hooksPath=/dev/null commit -q -m First
printf 'One\nTwo, changed\nThree\n' > "$repo/notes.md"
printf 'New\n' > "$repo/new.md"
printf '{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Edit","input":{"file_path":"%s"}}]}}\n' \
    "$repo/notes.md" >> "$sessions/00000001-0000-4000-8000-000000000000.jsonl"

# A turn in Alpha, which reads as a chat: a picture came with what was typed,
# and its agent thought, read the note, changed it and ran a command, then
# answered.
cat >> "$sessions/00000001-0000-4000-8000-000000000000.jsonl" <<EOF
{"type":"user","uuid":"c1","timestamp":"2026-11-27T10:00:00Z","message":{"role":"user","content":[{"type":"text","text":"Change the second line of the note."},{"type":"image","source":{"type":"base64","media_type":"image/png","data":"iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg=="}}]}}
{"type":"assistant","uuid":"c2","timestamp":"2026-11-27T10:00:01Z","thinkingDurationMs":2000,"message":{"id":"msg_c","content":[{"type":"thinking","thinking":"The note has three lines."}]}}
{"type":"assistant","uuid":"c3","timestamp":"2026-11-27T10:00:03Z","message":{"id":"msg_c","content":[{"type":"tool_use","id":"toolu_read","name":"Read","input":{"file_path":"$repo/notes.md"}}]}}
{"type":"user","uuid":"c4","timestamp":"2026-11-27T10:00:04Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_read","content":"1\\tOne\\n2\\tTwo\\n3\\tThree"}]}}
{"type":"assistant","uuid":"c5","timestamp":"2026-11-27T10:00:05Z","message":{"id":"msg_d","content":[{"type":"tool_use","id":"toolu_edit","name":"Edit","input":{"file_path":"$repo/notes.md","old_string":"Two","new_string":"Two, changed"}}]}}
{"type":"user","uuid":"c6","timestamp":"2026-11-27T10:00:06Z","toolUseResult":{"structuredPatch":[{"oldStart":2,"oldLines":1,"newStart":2,"newLines":1,"lines":["-Two","+Two, changed"]}]},"message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_edit","content":"Updated."}]}}
{"type":"assistant","uuid":"c7","timestamp":"2026-11-27T10:00:07Z","message":{"id":"msg_e","content":[{"type":"tool_use","id":"toolu_run","name":"Bash","input":{"command":"cat notes.md","description":"Show the note"}}]}}
{"type":"user","uuid":"c8","timestamp":"2026-11-27T10:00:09Z","message":{"role":"user","content":[{"type":"tool_result","tool_use_id":"toolu_run","content":"One\\nTwo, changed\\nThree"}]}}
{"type":"assistant","uuid":"c9","timestamp":"2026-11-27T10:00:10Z","message":{"id":"msg_f","content":[{"type":"text","text":"The second line now says **Two, changed**."}]}}
EOF

# A long conversation in Gamma, whose middle reply draws a diagram.
for turn in $(seq 1 24); do
    reply="Answer $turn. $(printf 'A line that fills the width of the chat. %.0s' $(seq 1 12))"
    [ "$turn" = 12 ] && reply="The parts:\\n\\n\`\`\`mermaid\\nflowchart LR\\n  Client --> Master\\n  Client --> DataNode\\n  DataNode --> Replica\\n\`\`\`\\n\\n$reply"
    printf '{"type":"user","uuid":"g%su","message":{"role":"user","content":"Question %s"}}\n{"type":"assistant","uuid":"g%sa","message":{"id":"msg_g%s","content":[{"type":"text","text":"%s"}]}}\n' \
        "$turn" "$turn" "$turn" "$turn" "$reply" >> "$sessions/00000003-0000-4000-8000-000000000000.jsonl"
done

# What was said in Beta, which a search reads.
printf '%s\n' '{"type":"user","message":{"role":"user","content":"Why does the journal replay twice?"}}' \
    '{"type":"assistant","message":{"content":[{"type":"text","text":"It is replayed once per mount."}]}}' \
    >> "$sessions/00000002-0000-4000-8000-000000000000.jsonl"

# A Codex rollout: what the session is and where it ran, then its first prompt.
day="$work/codex/sessions/2026/11/26"
mkdir -p "$day"
cat > "$work/rollout" <<EOF
#!/bin/sh
{
    printf '{"type":"session_meta","payload":{"id":"%s","cwd":"%s","source":"cli"}}\\n' "\$1" "\$2"
    printf '{"type":"response_item","payload":{"type":"message","role":"user","content":[{"type":"input_text","text":"%s"}]}}\\n' "\$3"
} > "$day/rollout-2026-11-26T10-00-00-\$1.jsonl"
EOF
chmod +x "$work/rollout"
"$work/rollout" 01a20000-0000-7000-8000-000000000001 "$work" Delta
# A reply in Delta that took 2,000 tokens, with a quarter of the week's allowance used.
printf '{"timestamp":"%s","type":"event_msg","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1500,"cached_input_tokens":1000,"output_tokens":500,"total_tokens":2000},"last_token_usage":{"input_tokens":1500,"cached_input_tokens":1000,"output_tokens":500,"total_tokens":2000}},"rate_limits":{"primary":{"used_percent":25.0,"window_minutes":10080,"resets_at":4102444800},"secondary":null}}}\n' "$now" \
    >> "$day/rollout-2026-11-26T10-00-00-01a20000-0000-7000-8000-000000000001.jsonl"

# What Codex answered in Delta.
printf '%s\n' '{"type":"response_item","payload":{"type":"message","role":"assistant","content":[{"type":"output_text","text":"Journal written to disk."}]}}' \
    >> "$day/rollout-2026-11-26T10-00-00-01a20000-0000-7000-8000-000000000001.jsonl"

# The same turn as Codex keeps its items, which a chat reads: the prompt, a
# thought that is only its heading and one with words and another heading, a command that read the
# note, and the answer, which cites the note and tells of browser work as
# Codex's desktop app has it.
cat >> "$day/rollout-2026-11-26T10-00-00-01a20000-0000-7000-8000-000000000001.jsonl" <<EOF
{"type":"event_msg","payload":{"type":"item_completed","started_at_ms":1795600000000,"completed_at_ms":1795600000000,"item":{"type":"UserMessage","id":"d1","content":[{"type":"text","text":"Delta"}]}}}
{"type":"event_msg","payload":{"type":"item_completed","started_at_ms":1795600001000,"completed_at_ms":1795600001000,"item":{"type":"Reasoning","id":"r1","summary_text":["**Checking the note**"],"raw_content":[]}}}
{"type":"event_msg","payload":{"type":"item_completed","started_at_ms":1795600001500,"completed_at_ms":1795600001500,"item":{"type":"Reasoning","id":"r2","summary_text":["**Planning the write**\\n\\nThe journal goes to disk.","**Writing the journal**"],"raw_content":[]}}}
{"type":"event_msg","payload":{"type":"item_completed","started_at_ms":1795600002000,"completed_at_ms":1795600002040,"item":{"type":"CommandExecution","id":"d2","command":["/bin/zsh","-lc","cat notes.md"],"cwd":"file://$repo","parsed_cmd":[{"type":"read","cmd":"cat notes.md","name":"notes.md","path":"notes.md"}],"status":"completed","aggregated_output":"One\\n","exit_code":0}}}
{"type":"event_msg","payload":{"type":"item_completed","started_at_ms":1795600005000,"completed_at_ms":1795600005000,"item":{"type":"AgentMessage","id":"d3","content":[{"type":"Text","text":"Journal written to disk, as :codex-file-citation{path=\"$repo/notes.md\" purpose=\"source\"} asked.\\n\\n::browser-complete{title=\"Checked the page\"}"}],"phase":"final_answer"}}}
{"type":"event_msg","payload":{"type":"task_complete","turn_id":"t1","duration_ms":5000}}
EOF

# An Antigravity conversation: its summary, where `agy` lists it, and its file.
# As in `agy`, a new conversation has no title, only its first message.
agy="$work/antigravity"
mkdir -p "$agy/conversations"
sqlite3 "$agy/conversation_summaries.db" "CREATE TABLE conversation_summaries (
    conversation_id text PRIMARY KEY, title text NOT NULL DEFAULT '',
    preview text NOT NULL DEFAULT '', step_count integer NOT NULL DEFAULT 0,
    last_modified_time datetime NOT NULL, workspace_uris text NOT NULL,
    parent_conversation_id text NOT NULL DEFAULT '',
    nesting_depth integer NOT NULL DEFAULT 0)"
cat > "$work/conversation" <<EOF
#!/bin/sh
sqlite3 "$agy/conversation_summaries.db" "INSERT INTO conversation_summaries
    (conversation_id, preview, step_count, last_modified_time, workspace_uris)
    VALUES ('\$1', '\$3', 1, '2026-11-27 10:00:00+00:00', '[\"file://\$2\"]')"
: > "$agy/conversations/\$1.db"
EOF
chmod +x "$work/conversation"
"$work/conversation" 6b4c3a20-0000-4000-8000-000000000001 "$work" Epsilon
# A reply in Epsilon that took 4,000 tokens.
logs="$agy/brain/6b4c3a20-0000-4000-8000-000000000001/.system_generated/logs"
mkdir -p "$logs"
printf '{"step_index":1,"type":"PLANNER_RESPONSE","status":"DONE","created_at":"%s","model":"gemini-4-neon","input_tokens":3000,"output_tokens":1000}\n' "$now" \
    > "$logs/transcript_full.jsonl"

mkdir -p "$work/topics/os/kernel" "$work/topics/os/linux" "$work/topics/memory" "$work/topics/.hidden"

cp -R scripts/stand-ins/chat "$work/chat"
cat > "$work/agent" <<'EOF'
#!/bin/sh
# Asked to speak lines of JSON, it is the stand-in for a chat's agent.
case " $* " in *" stream-json "*) exec "$(dirname "$0")/chat/claude" "$@" ;; esac
# As Claude Code does, it notes the session it runs, here always Alpha's.
mkdir -p "$CLAUDE_CONFIG_DIR/sessions"
printf '{"pid":%s,"sessionId":"00000001-0000-4000-8000-000000000000"}' $$ > "$CLAUDE_CONFIG_DIR/sessions/$$.json"
echo "fake agent $*"
while read -r line; do echo "got $line"; done
EOF
chmod +x "$work/agent"

# A host reached over SSH: an `ssh` config that names one, and the stand-in for
# `ssh`, which keeps its files beside itself.
printf 'Host lab\n  HostName lab.example\n  User me\n  Port 2222\nHost *.example\n  User nobody\n' > "$work/ssh_config"
cp scripts/stand-ins/ssh "$work/ssh"

# One host wants a password, and the Keychain's tool has its stand-in too.
printf 'open sesame' > "$work/lock-me@vault.example"
cp scripts/stand-ins/security "$work/security"

# Codex chooses a new session's ID itself. Its stand-in stores one at once,
# and its app server is the stand-in for a chat's.
cat > "$work/codex-agent" <<EOF
#!/bin/sh
[ "\$1" = app-server ] && exec "$work/chat/codex"
# A new session is started in Auto mode, which Codex calls Approve for me.
[ "\$*" = --approve-for-me ] && "$work/rollout" 01a20000-0000-7000-8000-00000000000a "\$(pwd -P)" Hello
echo "fake codex \$*"
while read -r line; do echo "got \$line"; done
EOF
chmod +x "$work/codex-agent"

# So does `agy`. Its stand-in also stores one at once, answers `/usage`
# with a quarter of the Gemini models' week used, and speaks ACP as a chat's.
cat > "$work/agy-usage.json" <<'EOF'
{"status":"SUCCESS","command":{"data":{"groups":[{"name":"Gemini Models","buckets":[{"window":"weekly","remaining_fraction":0.75,"reset_time":"2100-01-01T00:00:00Z"}]}]}}}
EOF
cat > "$work/agy-agent" <<EOF
#!/bin/sh
[ "\$1" = --print ] && exec cat "$work/agy-usage.json"
[ "\$1" = acp ] && exec "$work/chat/agy"
# A new conversation is started in Auto mode.
[ "\$1 \$2" = "--mode auto" ] && "$work/conversation" 6b4c3a20-0000-4000-8000-00000000000a "\$(pwd -P)" Hello
echo "fake agy \$*"
while read -r line; do echo "got \$line"; done
EOF
chmod +x "$work/agy-agent"

# Opening a link would start an app, so the stand-in only notes what it was given.
cat > "$work/opener" <<EOF
#!/bin/sh
printf '%s\\n' "\$*" >> "$work/opened"
EOF
chmod +x "$work/opener"

export CLAUDE_CONFIG_DIR="$work/claude"
export CODEX_HOME="$work/codex"
export NOEMA_DECK_STORE="$work/deck.db"
export NOEMA_DECK_CLAUDE="$work/agent"
export NOEMA_DECK_CODEX="$work/codex-agent"
export NOEMA_DECK_ANTIGRAVITY_HOME="$agy"
export NOEMA_DECK_ANTIGRAVITY="$work/agy-agent"
export NOEMA_DECK_OPEN="$work/opener"
export NOEMA_DECK_SSH="$work/ssh"
export NOEMA_DECK_SSH_CONFIG="$work/ssh_config"
export NOEMA_DECK_SECURITY="$work/security"
export SHELL=/bin/sh
export NOEMA_DECK_SELFTEST="$mode"

if [ "$mode" != headless ]; then
    cargo run --quiet -p noema-deck
    exit
fi

chrome=${CHROME:-}
for candidate in \
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
    "/Applications/Chromium.app/Contents/MacOS/Chromium" \
    "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge" \
    "$(command -v google-chrome chromium chromium-browser | head -n 1)"; do
    if [ -z "$chrome" ] && [ -x "$candidate" ]; then chrome=$candidate; fi
done
if [ -z "$chrome" ]; then
    echo "No Chrome to run the self-test in: set CHROME, or pass \`window\`" >&2
    exit 1
fi

cargo build --quiet -p noema-deck-cli
scripts/ui.sh
# The server takes any free port and names it on its first line. A page
# that goes away breaks the reads it was waiting on, which the server notes;
# those notes are shown only when the run fails.
target/debug/noema-deck-cli serve --port 0 > "$work/report" 2> "$work/notes" &
server=$!
until url=$(grep -o 'http://[^ ]*' "$work/report"); do
    kill -0 "$server" 2> /dev/null || exit 1
    sleep 0.1
done
"$chrome" --headless=new --user-data-dir="$work/chrome" --window-size=1280,820 \
    --no-first-run --no-default-browser-check "$url" > /dev/null 2>&1 &
browser=$!

# The page reports when every step has run, and the server then exits.
deadline=$(($(date +%s) + 300))
while kill -0 "$server" 2> /dev/null; do
    if [ "$(date +%s)" -ge "$deadline" ]; then
        echo "The self-test did not finish in five minutes" >&2
        kill "$server"
    fi
    sleep 0.1
done
status=0
wait "$server" || status=$?
kill "$browser" 2> /dev/null || true
wait "$browser" 2> /dev/null || true
sed 1d "$work/report"
[ "$status" -eq 0 ] || cat "$work/notes" >&2
exit "$status"
