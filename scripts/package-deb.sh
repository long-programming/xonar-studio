#!/bin/bash
# Build from the locked checkout and stage without installing anything.
set -euo pipefail
umask 022
if [[ $# != 1 ]]; then echo "Usage: $0 OUTPUT_DIRECTORY" >&2; exit 2; fi
destination=$(realpath -m -- "$1")
cd "$(dirname "$0")/.."
root=$PWD
export SOURCE_DATE_EPOCH=1 QT_RCC_SOURCE_DATE_OVERRIDE=1
scripts/build-release.sh --offline -p xonar-panel --features xonar-panel/desktop
target=$(cargo metadata --offline --no-deps --format-version 1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["target_directory"])')
bin="$target/release"
version=$("$bin/xonarctl" --version | cut -d' ' -f2)
# Sort development packages before the corresponding final Debian version.
version=${version/-/\~}
arch=$(dpkg --print-architecture)
stage=$(mktemp -d)
trap 'rm -rf -- "$stage"' EXIT
cd "$stage"
pkg="$stage/package"
install -Dm755 "$bin/xonarctl" "$pkg/usr/bin/xonarctl"
install -Dm755 "$bin/xonar-studio" "$pkg/usr/bin/xonar-studio"
install -Dm644 "$root/packaging/org.xonarstudio.Studio.desktop" "$pkg/usr/share/applications/org.xonarstudio.Studio.desktop"
install -Dm755 "$root/scripts/verify-panel.py" "$pkg/usr/share/xonar-studio/scripts/verify-panel.py"
install -Dm644 "$root/tests/fixtures/stx.json" "$pkg/usr/share/xonar-studio/tests/fixtures/stx.json"
install -Dm644 "$root/examples/hd598-mock.json" "$pkg/usr/share/xonar-studio/examples/hd598-mock.json"
docs="$pkg/usr/share/doc/xonar-studio"
install -Dm644 "$root/COPYING" "$docs/COPYING"
install -m644 "$root/docs/first-release.md" "$root/docs/mock-controls.md" "$root/docs/desktop-integration.md" "$root/docs/hardware-settings.md" "$docs/"
(cd "$root" && cargo metadata --offline --locked --format-version 1) > packages.json
python3 - "$docs" <<'PYTHON'
import json
from pathlib import Path
import shutil
import sys
licenses = Path(sys.argv[1]) / "licenses"
for crate in json.loads(Path("packages.json").read_text())["packages"]:
    if crate["source"] is None:
        continue
    target = licenses / (crate["name"] + "-" + crate["version"])
    target.mkdir(parents=True)
    for file in Path(crate["manifest_path"]).parent.iterdir():
        if file.is_file() and file.name.upper().startswith(("COPYING", "LICENSE", "NOTICE", "COPYRIGHT")):
            shutil.copyfile(file, target / file.name)
PYTHON
cat > "$docs/copyright" <<'COPYRIGHT'
Xonar Studio is distributed under the GNU General Public License, version 3 or
any later version. The complete license is in COPYING in this directory.
Per-crate licenses and copyright notices for Rust dependencies are in licenses/.
COPYRIGHT
mkdir -p debian "$pkg/DEBIAN" "$destination"
cat > debian/control <<'CONTROL'
Source: xonar-studio
Section: sound
Priority: optional
Maintainer: Xonar Studio contributors <xonar-studio@localhost>

Package: xonar-studio
Architecture: any
Description: Original Essence STX observation and offline control panel
CONTROL
deps=$(dpkg-shlibdeps -O -e"$pkg/usr/bin/xonarctl" -e"$pkg/usr/bin/xonar-studio")
cat > "$pkg/DEBIAN/control" <<CONTROL
Package: xonar-studio
Version: $version
Architecture: $arch
Section: sound
Priority: optional
Maintainer: Xonar Studio contributors <xonar-studio@localhost>
Depends: ${deps#shlibs:Depends=}, qt6-qpa-plugins, qml6-module-org-kde-kirigami, qml6-module-qtquick, qml6-module-qtquick-window, qml6-module-qtquick-controls, qml6-module-qtquick-layouts, qml6-module-qtquick-templates, qml6-module-qtqml-workerscript, pipewire-bin, coreutils, python3-gi, gir1.2-atspi-2.0, at-spi2-core, python3-dbus
Description: Original Essence STX hardware settings and status panel
 Native Kirigami panel with Plasma tray and read-only D-Bus status, ALSA and
 PipeWire diagnostics, guarded mock controls and portable headphone profiles.
CONTROL
# Set directory and payload timestamps as well as normalized tar ownership.
find "$pkg" -exec touch -h -d "@$SOURCE_DATE_EPOCH" {} +
name="xonar-studio_${version}_${arch}.deb"
dpkg-deb --build --root-owner-group -Zxz "$pkg" "$stage/$name"
install -m644 "$stage/$name" "$destination/$name"
