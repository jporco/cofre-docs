#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
BIN="$(realpath "${1:-target/debug/cofre-docs}")"
tmp=$(mktemp -d)
app= x=
trap 'if [ -n "$app" ]; then kill "$app" 2>/dev/null || :; fi; if [ -n "$x" ]; then kill "$x" 2>/dev/null || :; fi; rm -rf "$tmp"' EXIT
Xvfb -displayfd 3 -screen 0 1360x760x24 3>"$tmp/display" >"$tmp/x.log" 2>&1 & x=$!
for _ in {1..50}; do [ ! -s "$tmp/display" ] || break; sleep .1; done
export DISPLAY=":$(cat "$tmp/display")" WINIT_UNIX_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1
unset WAYLAND_DISPLAY WAYLAND_SOCKET
"$BIN" --demo >"$tmp/app.log" 2>&1 & app=$!
win=$(timeout 12 xdotool search --sync --onlyvisible --name 'cofre-docs' | head -1)
test -n "$win"
# Echoing a screenshot is intentionally optional; the demo contains no real data.
if [ -n "${COFRE_SCREENSHOT:-}" ]; then import -window "$win" "$COFRE_SCREENSHOT"; fi
kill -0 "$app"
printf 'Demonstração Linux abriu em sessão gráfica isolada.\n'
