#!/bin/sh
# Capture the real terminal reader on a private X display. Run from the repo root
# with xvfb-run -a -s '-screen 0 1920x1080x24' sh scripts/terminal-shot.sh
set -eu
cargo build --locked -p readback-cli
cli=${CARGO_TARGET_DIR:-target}/debug/readback
out=${READBACK_SHOTS:-target/shots}
mkdir -p "$out"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
export READBACK_DATA_DIR="$work/data" XDG_CONFIG_HOME="$work/config" XDG_RUNTIME_DIR="$work"
export LIBGL_ALWAYS_SOFTWARE=1 COLORTERM=truecolor
unset NO_COLOR WAYLAND_DISPLAY
guide=$("$cli" tour)
cmp docs/field-guide.md "$guide"

# Use a PTY for input and wait for the first discussion before taking the shot.
cat >"$work/alacritty.toml" <<'TOML'
ipc_socket = false
[window]
dimensions = { columns = 112, lines = 26 }
[font]
normal = { family = "DejaVu Sans Mono" }
size = 16.5
TOML
export cli guide work
cat >"$work/reader.sh" <<'READER'
stty -echo
{
    printf '.'
    while [ ! -e "$work/done" ]; do sleep 0.1; done
    printf '\033'
    sleep 0.2
    printf q
} | script -qefc 'stty rows 26 cols 112; exec "$cli" read "$guide" --theme dark' "$work/frame"
READER
timeout 30 alacritty --config-file "$work/alacritty.toml" --title ReadbackShot -e sh "$work/reader.sh" &
pid=$!
trap 'kill "$pid" 2>/dev/null || true; rm -rf "$work"' EXIT
until grep -aq "ten minutes" "$work/frame" 2>/dev/null; do
    kill -0 "$pid" || exit 1
    sleep 0.1
done
sleep 0.3
window=$(xwininfo -root -tree | awk '/"ReadbackShot"/ { print $1; exit }')
test -n "$window"
ffmpeg -nostdin -v error -y -f x11grab -draw_mouse 0 -window_id "$window" -i "$DISPLAY" \
    -frames:v 1 -update 1 "$out/terminal-dark.png"
touch "$work/done"
wait "$pid"
trap 'rm -rf "$work"' EXIT
