#!/bin/bash
# Calls the ticker's tools every way a packaged app offers them: the command line, MCP over HTTP and AppleScript.
# Package the app first with `C5_TOOLS__HTTP=true fsr package app` from this folder: a sandboxed app listens only when it was packaged to. macOS asks once before Terminal may script Ticker.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
app="$here/dist/macos/Ticker.app"
binary="$app/Contents/MacOS/ticker_desktop_ts"
token="exercise-$$"
port=32250

if [ ! -x "$binary" ]; then
  echo "no packaged app at $app: run \`C5_TOOLS__HTTP=true fsr package app\` in $here first" >&2
  exit 1
fi
if ! codesign -d --entitlements - --xml "$app" 2>/dev/null | grep -q network.server; then
  echo "$app may not listen: package it again with \`C5_TOOLS__HTTP=true fsr package app\`" >&2
  exit 1
fi

step() { printf '\n== %s\n' "$1"; }

step "the command line"
"$binary" tools
"$binary" call ticker_pushed

step "the app in its window, serving MCP over HTTP on $port"
C5_TOOLS__HTTP=true C5_TOOLS__TOKEN="$token" "$binary" &
running=$!
trap 'kill "$running" 2>/dev/null || true' EXIT
until curl -s -o /dev/null "http://127.0.0.1:$port/__fsr/mcp"; do sleep 0.2; done
sleep 3

mcp() {
  curl -s -X POST "http://127.0.0.1:$port/__fsr/mcp" -H "Authorization: Bearer $token" -H 'Content-Type: application/json' \
    -d "{\"jsonrpc\":\"2.0\",\"id\":1,\"method\":\"tools/call\",\"params\":{\"name\":\"$1\",\"arguments\":{}}}"
  echo
}

step "MCP: how many words were pushed, then a look at the window"
mcp ticker_pushed
mcp ticker_look

step "AppleScript: the same tools as commands of Ticker's dictionary"
osascript -e 'tell application "Ticker" to pushed'
osascript -e 'tell application "Ticker" to look'
osascript -e 'tell application "Ticker" to start over'
osascript -e 'tell application "Ticker" to pushed'

step "Shortcuts"
echo "Open Shortcuts, search for Ticker and add its Look action to a shortcut. Running it answers the same JSON."

step "the pictures"
echo "MCP and AppleScript each wrote the picture at the path they answered above; open it to see the window."
