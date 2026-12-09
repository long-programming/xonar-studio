#!/usr/bin/env bash
# Read-only system summary. Do not need root for most fields.
set -u
printf 'Kernel: '; uname -r
printf '\nOS:\n'; sed -n '1,8p' /etc/os-release
printf '\nALSA cards:\n'; cat /proc/asound/cards || true
printf '\nDriver:\n'; modinfo snd_virtuoso 2>/dev/null | grep -E '^(filename|version|vermagic|description):' || true
printf '\nPCI devices:\n'; lspci -nnk | grep -A 5 -Ei '13f6:8788|audio device|multimedia audio' || true
printf '\nSecure Boot:\n'; if command -v mokutil >/dev/null; then mokutil --sb-state 2>&1; else echo 'mokutil unavailable'; fi
printf '\nSource package:\n'; dpkg-query -W -f='${Package} ${Version}\n' 'linux-source*' 2>/dev/null || true
printf '\nAudio modules:\n'; lsmod | grep -E '^(snd_virtuoso|snd_oxygen_lib)' || true
printf '\nKernel headers:\n'; ls -ld "/lib/modules/$(uname -r)/build" 2>/dev/null || true
