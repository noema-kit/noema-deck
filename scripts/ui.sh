#!/bin/sh
# Builds the interface into ui/dist, which `noema-deck-cli serve` serves.
# Fetches its packages first when they are missing or the lockfile is newer.
set -eu
cd "$(dirname "$0")/../ui"
[ node_modules/.package-lock.json -nt package-lock.json ] || npm ci --no-fund --no-audit
npm run --silent build -- --logLevel warn
