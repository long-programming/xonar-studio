#!/usr/bin/env bash
# Temporary in-memory replacement. The original distro module remains on disk.
set -euo pipefail
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
MODULE=${1:-"$HERE/build/$(uname -r)/sound/pci/oxygen/snd-virtuoso.ko"}
if [[ ! -f "$MODULE" ]]; then
  echo "ERROR: module not found: $MODULE" >&2
  exit 2
fi
KREL=$(uname -r)
VERMAGIC=$(modinfo -F vermagic "$MODULE")
if [[ "$VERMAGIC" != "$KREL "* ]]; then
  echo "ERROR: module vermagic '$VERMAGIC' does not match '$KREL'" >&2
  exit 1
fi
if command -v mokutil >/dev/null 2>&1 && mokutil --sb-state 2>/dev/null | grep -qi '^SecureBoot enabled'; then
  echo "Secure Boot is enabled. An unsigned local module cannot be loaded." >&2
  echo "Sign it with an enrolled MOK first; see Ubuntu kernel module docs." >&2
  exit 1
fi
if [[ ! -e /sys/module/snd_virtuoso ]]; then
  echo "ERROR: stock snd_virtuoso is not currently loaded; check your audio device." >&2
  exit 1
fi
if [[ -e /sys/module/snd_virtuoso/parameters/stx_relay_antipop ]]; then
  echo "ERROR: patched module seems already loaded; restore it first." >&2
  exit 1
fi
echo "Temporarily unloading stock snd_virtuoso. Close applications using ALSA audio if busy."
if ! sudo modprobe -r snd_virtuoso; then
  echo "Stock module remains loaded. No changes were made." >&2
  exit 1
fi
# modprobe -r may also remove snd-oxygen-lib after unloading snd-virtuoso.
# insmod does NOT resolve dependencies automatically; load its support library.
if ! sudo modprobe snd_oxygen_lib; then
  echo "Failed to load the stock Oxygen support library; restoring stock driver." >&2
  sudo modprobe snd_virtuoso || true
  exit 1
fi
if ! sudo insmod "$MODULE"; then
  echo "Trial module failed to load; restoring stock driver." >&2
  sudo modprobe snd_virtuoso || true
  exit 1
fi
if [[ ! -e /sys/module/snd_virtuoso/parameters/stx_relay_antipop ]]; then
  echo "Trial module loaded but parameters are absent. Restoring stock driver." >&2
  sudo modprobe -r snd_virtuoso || true
  sudo modprobe snd_virtuoso || true
  exit 1
fi
echo "Trial module loaded; protection is OFF by default."
"$HERE/stxctl.sh" status
printf 'Enable only with speakers turned down: %s/stxctl.sh on 300 300\n' "$HERE"
printf 'Rollback: %s/restore-stock.sh  (or reboot)\n' "$HERE"
