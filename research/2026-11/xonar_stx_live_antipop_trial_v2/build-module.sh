#!/usr/bin/env bash
# Prepare a scratch copy of the distro's driver source, patch it, and build
# only snd-virtuoso. Never changes system files or the provided source tree.
set -euo pipefail
MODE=build
if [[ ${1:-} == --prepare-only ]]; then
  MODE=prepare
  shift
fi
if [[ $# -ne 1 || ! -f "$1/sound/pci/oxygen/xonar_pcm179x.c" ]]; then
  echo "Usage: $0 [--prepare-only] /path/to/extracted/matching/ubuntu-kernel-source" >&2
  exit 2
fi
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
SOURCE=$(cd "$1" && pwd)
KREL=$(uname -r)
KBASE=${KREL%%-*}
WORK="$HERE/build/$KREL"
FILE="$SOURCE/Makefile"
if [[ -f "$FILE" ]]; then
  val() { sed -n -E "s/^[[:space:]]*$1[[:space:]]*=[[:space:]]*([0-9]+).*/\\1/p" "$FILE" | head -n 1; }
  sbase="$(val VERSION).$(val PATCHLEVEL).$(val SUBLEVEL)"
  # Ubuntu deliberately uses an ABI release such as 7.0.0-44-generic
  # even when the underlying source Makefile has been updated to 7.0.14.
  # A matching Ubuntu package revision is the authoritative check below.
  # Still reject entirely different kernel series here.
  if [[ "${sbase%.*}" != "${KBASE%.*}" ]]; then
    echo "ERROR: source series $sbase does not match kernel series $KBASE" >&2
    exit 1
  fi
fi
# Require matching Ubuntu source-package revision when both are available.
# The same base kernel version may have multiple ABI/security builds.
SOURCE_VERSION=""
for CHLOG in "$SOURCE/debian.master/changelog" "$SOURCE/debian/changelog"; do
  if [[ -r "$CHLOG" ]]; then
    SOURCE_VERSION=$(sed -nE '1s/^[^ ]+[[:space:]]+\(([^)]+)\).*/\1/p' "$CHLOG")
    break
  fi
done
BINARY_VERSION=""
for P in "linux-image-unsigned-$KREL" "linux-image-$KREL" "linux-modules-$KREL"; do
  if BINARY_VERSION=$(dpkg-query -W -f='${Version}' "$P" 2>/dev/null); then
    [[ -n "$BINARY_VERSION" ]] && break
  fi
done
if [[ -n "$SOURCE_VERSION" && -n "$BINARY_VERSION" && "$SOURCE_VERSION" != "$BINARY_VERSION" ]]; then
  echo "ERROR: source package version '$SOURCE_VERSION' differs from installed kernel '$BINARY_VERSION'" >&2
  echo "Obtain the exact Ubuntu source package/release tag, not a newer one." >&2
  exit 1
fi
# A major/minor match is NOT enough to build a module for Ubuntu with
# CONFIG_MODVERSIONS. Require a precise, installed-package revision match.
if [[ -z "$SOURCE_VERSION" || -z "$BINARY_VERSION" ]]; then
  echo "ERROR: cannot verify exact Ubuntu source and installed kernel package revisions." >&2
  echo "Source changelog version: '${SOURCE_VERSION:-not found}'" >&2
  echo "Installed kernel package version: '${BINARY_VERSION:-not found}'" >&2
  echo "Inspect SOURCE/debian.master/changelog and dpkg-query for linux-modules-$KREL." >&2
  exit 1
fi
if [[ -f "$FILE" && "$sbase" != "$KBASE" ]]; then
  echo "NOTE: upstream Makefile version $sbase differs from Ubuntu ABI $KBASE;" >&2
  echo "      allowing it because exact source and kernel package revisions match: $SOURCE_VERSION" >&2
fi
printf 'Validated Ubuntu kernel source/package version: %s (running %s)\n' "$SOURCE_VERSION" "$KREL"
if [[ -e "$WORK" ]]; then
  echo "ERROR: scratch build already exists: $WORK" >&2
  echo "Rename/move it explicitly before starting a new build." >&2
  exit 1
fi
mkdir -p "$WORK/sound/pci/oxygen"
cp -a "$SOURCE/sound/pci/oxygen/." "$WORK/sound/pci/oxygen/"
cat > "$WORK/sound/pci/oxygen/Makefile" <<'MAKEFILE'
# Build only the standard snd-virtuoso driver as a temporary external module.
obj-m += snd-virtuoso.o
snd-virtuoso-y := virtuoso.o xonar_lib.o xonar_pcm179x.o \
                  xonar_cs43xx.o xonar_wm87x6.o xonar_hdmi.o
MAKEFILE
(
  cd "$WORK"
  patch -p1 --batch --dry-run < "$HERE/0001-stx-live-antipop.patch"
  patch -p1 --batch < "$HERE/0001-stx-live-antipop.patch"
)
if [[ "$MODE" == prepare ]]; then
  echo "Prepared and patched scratch source at $WORK"
  exit 0
fi
HEADERS="/lib/modules/$KREL/build"
if [[ ! -d "$HEADERS" ]]; then
  echo "ERROR: missing matching kernel headers: $HEADERS" >&2
  echo "Install: sudo apt install linux-headers-$KREL" >&2
  exit 1
fi
make -C "$HEADERS" M="$WORK/sound/pci/oxygen" -j4 modules
MODULE="$WORK/sound/pci/oxygen/snd-virtuoso.ko"
test -f "$MODULE"
VERMAGIC=$(modinfo -F vermagic "$MODULE")
if [[ "$VERMAGIC" != "$KREL "* ]]; then
  echo "ERROR: unexpected vermagic: $VERMAGIC (kernel $KREL)" >&2
  exit 1
fi
printf '\nBuilt temporary module: %s\nvermagic: %s\n' "$MODULE" "$VERMAGIC"
echo "No system module has been replaced. To load:"
echo "  $HERE/load-trial.sh $MODULE"
