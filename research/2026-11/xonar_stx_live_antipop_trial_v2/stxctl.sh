#!/usr/bin/env bash
# Runtime controls for the experimental anti-pop patch.
set -euo pipefail
P=/sys/module/snd_virtuoso/parameters
if [[ ! -f "$P/stx_relay_antipop" ]]; then
  echo "Experimental snd_virtuoso not loaded (parameters unavailable)." >&2
  exit 1
fi
status() {
  printf 'Protection: %s\n' "$(cat "$P/stx_relay_antipop")"
  printf 'Pre-switch wait: %s ms\n' "$(cat "$P/stx_antipop_pre_ms")"
  printf 'Post-switch wait: %s ms\n' "$(cat "$P/stx_antipop_post_ms")"
}
valid_ms() {
  [[ "$1" =~ ^[0-9]{1,4}$ ]] && (( 10#$1 <= 2000 ))
}
case ${1:-} in
  status) status ;;
  off)
    printf '0\n' | sudo tee "$P/stx_relay_antipop" >/dev/null
    status ;;
  on)
    if [[ $# -ne 3 ]] || ! valid_ms "$2" || ! valid_ms "$3"; then
      echo "Usage: $0 on PRE_MS POST_MS (each 0..2000)" >&2
      exit 2
    fi
    # Always disable first so switching parameters is atomic at operator level.
    printf '0\n' | sudo tee "$P/stx_relay_antipop" >/dev/null
    printf '%s\n' "$((10#$2))" | sudo tee "$P/stx_antipop_pre_ms" >/dev/null
    printf '%s\n' "$((10#$3))" | sudo tee "$P/stx_antipop_post_ms" >/dev/null
    printf '1\n' | sudo tee "$P/stx_relay_antipop" >/dev/null
    status ;;
  *)
    echo "Usage: $0 status | off | on PRE_MS POST_MS" >&2
    exit 2 ;;
esac
