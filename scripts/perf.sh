#!/bin/sh
# Measures Deck on made-up records: the CLI's cold commands, the interface's
# common operations, and what the core and the page hold. By default
# `noema-deck-cli serve` serves the interface to a headless Chrome; pass
# `window` to time the real desktop window instead. Release builds are
# measured. SCALE (default 1) multiplies how many sessions there are, and
# about 500 Claude Code and 250 Codex sessions, with three long chats, are
# written at 1. Nothing of yours is read or changed.
set -eu
cd "$(dirname "$0")/.."
mode=${1:-headless}

work=${TMPDIR:-/tmp}/noema-deck-perf
rm -rf "$work"
mkdir -p "$work/antigravity"
work=$(cd "$work" && pwd -P)
node scripts/perf/fixture.mjs "$work" "${SCALE:-1}"

export CLAUDE_CONFIG_DIR="$work/claude"
export CODEX_HOME="$work/codex"
export NOEMA_DECK_STORE="$work/deck.db"
export NOEMA_DECK_ANTIGRAVITY_HOME="$work/antigravity"
# No agent runs: chats are only read, and a typed one would find nothing.
export NOEMA_DECK_CLAUDE=/usr/bin/false NOEMA_DECK_CODEX=/usr/bin/false NOEMA_DECK_ANTIGRAVITY=/usr/bin/false
export SHELL=/bin/sh
export NOEMA_DECK_SELFTEST=perf

# Prints a process's resident memory in MB.
rss() { ps -o rss= -p "$1" 2> /dev/null | awk '{ printf "%d", $1 / 1024 }'; }
# The highest memory each named process reaches, sampled into `$work/peaks`
# until the process `$1` ends; the rest are `label pid` pairs, given as a
# command that prints them, run each sample since a browser's pages come and go.
watch_memory() {
    while kill -0 "$1" 2> /dev/null; do
        sh -c "$2" | while read -r label pid; do
            echo "$label $(rss "$pid")"
        done
        sleep 0.5
    done | awk '$2 > peak[$1] { peak[$1] = $2 } END { for (label in peak) printf "%-38s%6d MB\n", label, peak[label] }' > "$work/peaks"
}

if [ "$mode" = window ]; then
    cargo build --quiet --release -p noema-deck
    scripts/ui.sh
    known=$(pgrep -f com.apple.WebKit.WebContent | tr '\n' ' ')
    target/release/noema-deck > "$work/report" &
    app=$!
    watch_memory "$app" "echo core $app; for pid in \$(pgrep -f com.apple.WebKit.WebContent); do case ' $known ' in *\" \$pid \"*) ;; *) echo page \$pid ;; esac; done" &
    wait "$app" || true
else
    chrome=${CHROME:-}
    for candidate in \
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome" \
        "/Applications/Chromium.app/Contents/MacOS/Chromium" \
        "$(command -v google-chrome chromium chromium-browser | head -n 1)"; do
        if [ -z "$chrome" ] && [ -x "$candidate" ]; then chrome=$candidate; fi
    done
    [ -n "$chrome" ] || { echo "No Chrome to measure in: set CHROME, or pass \`window\`" >&2; exit 1; }
    cargo build --quiet --release -p noema-deck-cli
    scripts/ui.sh

    cli=target/release/noema-deck-cli
    $cli sessions > /dev/null # Makes the store, which only a first run does.
    echo "cold command                                  took   memory"
    for command in sessions "search flushes" usage; do
        # shellcheck disable=SC2086 # The command's words are its arguments.
        /usr/bin/time -l $cli $command > /dev/null 2> "$work/time"
        awk -v name="$command" '/real/ { took = $1 } /maximum resident/ { mb = $1 / 1048576 } END { printf "%-42s%6.2f s%6d MB\n", name, took, mb }' "$work/time"
    done
    echo

    $cli serve --port 0 --ui ui/dist > "$work/report" 2> "$work/notes" &
    server=$!
    until url=$(grep -o 'http://[^ ]*' "$work/report"); do
        kill -0 "$server" 2> /dev/null || exit 1
        sleep 0.1
    done
    "$chrome" --headless=new --user-data-dir="$work/chrome" --window-size=1440,900 \
        --no-first-run --no-default-browser-check --enable-precise-memory-info \
        --js-flags=--expose-gc "$url" > /dev/null 2>&1 &
    browser=$!
    watch_memory "$server" "echo core $server; ps -A -o pid=,command= | awk '/--type=renderer/ && /noema-deck-perf/ && !/awk/ { print \"page\", \$1 }'" &
    deadline=$(($(date +%s) + 300))
    while kill -0 "$server" 2> /dev/null; do
        if [ "$(date +%s)" -ge "$deadline" ]; then
            echo "The timings did not finish in five minutes" >&2
            kill "$server"
        fi
        sleep 0.2
    done
    status=0
    wait "$server" || status=$?
    kill "$browser" 2> /dev/null || true
    [ "$status" -eq 0 ] || { cat "$work/report" "$work/notes" >&2; exit "$status"; }
fi
wait
grep -v '^Serving\|^JSON' "$work/report"
echo
echo "peak memory"
sort "$work/peaks"
echo
du -ch "$work"/deck.db* | awk 'END { print "store on disk: " $1 }'
grep '^JSON' "$work/report" | cut -c6- > "$work/perf.json"
echo "As JSON: $work/perf.json"
