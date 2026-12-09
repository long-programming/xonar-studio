#!/usr/bin/env bash
# Return to the distro kernel's original module without touching module files.
set -euo pipefail
if [[ ! -e /sys/module/snd_virtuoso ]]; then
  echo "snd_virtuoso is not currently loaded; loading stock module."
  sudo modprobe snd_virtuoso
  exit 0
fi
if [[ -e /sys/module/snd_virtuoso/parameters/stx_relay_antipop ]]; then
  printf '0\n' | sudo tee /sys/module/snd_virtuoso/parameters/stx_relay_antipop >/dev/null
fi
if ! sudo modprobe -r snd_virtuoso; then
  echo "Unable to unload (module in use). Close audio applications and retry." >&2
  echo "In the meantime, the experimental anti-pop function has been disabled." >&2
  exit 1
fi
sudo modprobe snd_virtuoso
echo "Restored the original Ubuntu snd_virtuoso module."
