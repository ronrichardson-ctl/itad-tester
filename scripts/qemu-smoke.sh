#!/usr/bin/env bash
#
# Headless boot smoke test for the ITAD Tester ISO.
#
# v1 is deliberately PERMISSIVE (see CLAUDE.md): it asserts the ISO boots far
# enough under QEMU to render a non-blank screen — NOT that the TUI rendered
# any specific content. A kernel panic or failed boot either leaves the VGA
# framebuffer black or makes QEMU exit early (we pass -no-reboot); a booted
# ratatui TUI fills the screen with borders and text, which reads as a high
# ratio of non-black pixels.
#
# Why screen inspection and not a serial-log grep: the shipped kernel cmdline
# is "boot=live components quiet toram noeject" — `quiet`, no console=ttyS0 —
# so systemd's "Started ..." lines never reach the serial port. Rebuilding the
# ISO just to add a console= would mean smoke-testing something other than the
# real artifact, so we read the VGA framebuffer via QMP screendump instead.
#
# Tightening this to assert specific TUI content is a deliberate follow-up.
#
#   scripts/qemu-smoke.sh <path-to-iso>
set -euo pipefail

ISO="${1:?usage: qemu-smoke.sh <path-to-iso>}"
[ -r "$ISO" ] || { echo "::error::ISO not readable: $ISO"; exit 1; }

QMP_SOCK="$(mktemp -u /tmp/itad-qmp.XXXXXX)"
SHOT="$(mktemp -u /tmp/itad-screen.XXXXXX.ppm)"
QEMU_LOG="$(mktemp /tmp/itad-qemu.XXXXXX.log)"
MEM_MB=4096          # toram copies the ~700 MB squashfs into RAM
DEADLINE=300         # hard cap in seconds (pure-TCG boot is slow)
FIRST_CHECK=60       # don't screendump before the squashfs is in RAM
POLL=10              # seconds between checks
THRESHOLD="0.01"     # >=1% non-black pixels == "something rendered"

QEMU_PID=""
cleanup() {
  [ -n "$QEMU_PID" ] && kill "$QEMU_PID" 2>/dev/null || true
  rm -f "$SHOT" "$QMP_SOCK" "$QEMU_LOG"
}
trap cleanup EXIT

echo "Booting $ISO under QEMU (TCG, headless, ${MEM_MB} MB, BIOS)..."
qemu-system-x86_64 \
  -m "$MEM_MB" -smp 2 -cpu max \
  -machine pc -accel tcg \
  -boot d -cdrom "$ISO" \
  -display none -vga std \
  -no-reboot \
  -qmp "unix:${QMP_SOCK},server=on,wait=off" \
  >"$QEMU_LOG" 2>&1 &
QEMU_PID=$!

# Drive QMP (handshake + screendump) over the unix socket.
screendump() {
  python3 - "$QMP_SOCK" "$SHOT" <<'PY'
import socket, json, sys
sock_path, out = sys.argv[1], sys.argv[2]
s = socket.socket(socket.AF_UNIX); s.settimeout(15); s.connect(sock_path)
f = s.makefile("rwb", buffering=0)
f.readline()                                             # QMP greeting
f.write(b'{"execute":"qmp_capabilities"}\n'); f.readline()
f.write(json.dumps({"execute": "screendump",
                    "arguments": {"filename": out}}).encode() + b"\n")
while True:                                              # skip async events
    line = f.readline()
    if not line:
        sys.exit("QMP closed before screendump returned")
    msg = json.loads(line)
    if "error" in msg:
        sys.exit("screendump error: %s" % msg)
    if "return" in msg:
        break
PY
}

# Fraction of sampled pixels that are not pure black, from a binary P6 PPM.
nonblack_ratio() {
  python3 - "$SHOT" <<'PY'
import sys
data = open(sys.argv[1], "rb").read()
if data[:2] != b"P6":
    print("0.0"); sys.exit()
idx, fields = 2, []
while len(fields) < 3:                                   # width height maxval
    while idx < len(data) and data[idx] in b" \t\n\r": idx += 1
    start = idx
    while idx < len(data) and data[idx] not in b" \t\n\r": idx += 1
    fields.append(int(data[start:idx]))
idx += 1                                                 # one whitespace after maxval
w, h, _ = fields
pix, total = data[idx:], w * h
if total == 0:
    print("0.0"); sys.exit()
step = max(1, total // 200000)                           # sample to stay fast
seen = nonblack = 0
for p in range(0, total, step):
    o = p * 3
    if o + 3 > len(pix): break
    seen += 1
    if pix[o] or pix[o + 1] or pix[o + 2]:
        nonblack += 1
print(f"{(nonblack / seen) if seen else 0.0:.4f}")
PY
}

t=0
while [ "$t" -lt "$DEADLINE" ]; do
  if ! kill -0 "$QEMU_PID" 2>/dev/null; then
    echo "::error::QEMU exited early (kernel panic or boot failure). Log tail:"
    tail -n 40 "$QEMU_LOG" || true
    exit 1
  fi
  if [ "$t" -ge "$FIRST_CHECK" ]; then
    if screendump 2>/dev/null && [ -s "$SHOT" ]; then
      ratio="$(nonblack_ratio || echo 0)"
      echo "t=${t}s non-black ratio=${ratio}"
      if awk "BEGIN { exit !($ratio >= $THRESHOLD) }"; then
        echo "PASS: ISO booted and rendered a non-blank screen (ratio=$ratio at ${t}s)."
        exit 0
      fi
    fi
  fi
  sleep "$POLL"; t=$((t + POLL))
done

echo "::error::ISO did not render a non-blank screen within ${DEADLINE}s."
tail -n 40 "$QEMU_LOG" || true
exit 1
