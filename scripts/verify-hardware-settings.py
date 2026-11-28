#!/usr/bin/python3
"""Verify the live ALSA editor against a userspace STX in an isolated /dev and /sys."""

import argparse
import fcntl
import json
import shutil
from pathlib import Path
import subprocess
import tempfile

root = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("binary", type=Path)
parser.add_argument(
    "--panel",
    action="store_true",
    help="also drive the window on a test display with AT-SPI",
)
args = parser.parse_args()
binary = str(args.binary.resolve())
slot = "0000:fe:00.0"
uevent = f"DRIVER=snd_virtuoso\nPCI_ID=13F6:8788\nPCI_SUBSYS_ID=1043:835C\nPCI_SLOT_NAME={slot}\n"

with tempfile.TemporaryDirectory(prefix="xonar-virtual-") as tmp:
    lab = Path(tmp)
    node = lab / "sound/card23"
    (node / "device").mkdir(parents=True)
    (node / "device/uevent").write_text(uevent)
    (node / "id").write_text("STX\n")
    module = lab / "module/snd_virtuoso/parameters"
    module.mkdir(parents=True)
    subprocess.run(
        [
            "cc",
            "-Wall",
            "-Werror",
            "-shared",
            "-fPIC",
            str(root / "tests/virtual-stx.c"),
            "-lasound",
            "-o",
            str(lab / "virtual.so"),
        ],
        check=True,
    )
    # Never expose a real sound device or the host's audio server to this test.
    sandbox = [
        "bwrap",
        "--die-with-parent",
        "--ro-bind",
        "/",
        "/",
        "--dev",
        "/dev",
        "--tmpfs",
        "/sys",
        "--dir",
        "/sys/class",
        "--ro-bind",
        str(lab / "sound"),
        "/sys/class/sound",
        "--ro-bind",
        str(lab / "module"),
        "/sys/module",
        "--bind",
        tmp,
        "/mnt",
        "--setenv",
        "LD_PRELOAD",
        "/mnt/virtual.so",
        "--setenv",
        "PIPEWIRE_RUNTIME_DIR",
        "/mnt",
        "--setenv",
        "PIPEWIRE_REMOTE",
        "offline",
    ]
    assert subprocess.run([*sandbox, "test", "!", "-e", "/dev/snd"]).returncode == 0
    state = lab / "state"
    # Each virtual control has two bytes reserved, even when mono. Several
    # opening values deliberately differ from the reference driver defaults.
    opening = bytes([1, 0, 0, 0, 0, 0, 0, 0, 23, 0, 0, 0, 1, 0, 0, 0, 21, 17, 1, 0])

    def run(argv, *, edit=None, fault=None, success=True):
        options = ["--setenv", "XONAR_TEST_FAULT", fault] if fault else []
        result = subprocess.run(
            [*sandbox, *options, *argv],
            text=True,
            input=json.dumps(edit) if edit is not None else None,
            capture_output=True,
            timeout=60,
        )
        assert (result.returncode == 0) == success, (
            argv,
            result.returncode,
            result.stderr,
        )
        return result

    def view(**kw):
        return json.loads(
            run([binary, "--hardware-settings", slot, "STX"], **kw).stdout
        )

    def request(v, name, values):
        return {
            "name": name,
            "target": v["target"],
            "values": values,
            "expected": {s["name"]: s["values"] for s in v["settings"]},
        }

    def apply(edit, **kw):
        return run([binary, "--apply-hardware-setting"], edit=edit, **kw)

    for modified in (False, True):
        if modified:
            for key, value in (
                ("stx_relay_antipop", "Y"),
                ("stx_antipop_pre_ms", "100"),
                ("stx_antipop_post_ms", "100"),
            ):
                (module / key).write_text(value + "\n")
        state.write_bytes(opening)
        initial = view()
        assert len(initial["settings"]) == 10 and state.read_bytes() == opening
        defaults = {entry["label"]: entry["default"] for entry in initial["settings"]}
        assert defaults == {
            "DAC filter": 0,
            "DAC de-emphasis": 0,
            "Microphone jack": None,
            "Microphone capture": 0,
            "Microphone capture level": 23,
            "Microphone boost (+20 dB)": 0,
            "Line capture": 1,
            "Aux capture": 0,
            "Aux capture level": 23,
            "S/PDIF capture validity check": None,
        }
        dac = json.loads(run([binary, "--snapshot"]).stdout)["cards"][0]
        assert dac["antipop"] == (
            {key.name: key.read_text().strip() for key in module.iterdir()}
            if modified
            else {}
        )
        for entry in initial["settings"]:
            current = view()
            name = entry["name"]
            before = next(s for s in current["settings"] if s["name"] == name)
            target = [
                (v + i + 1) % len(before["choices"])
                for i, v in enumerate(before["values"])
            ]
            edit = request(current, name, target)
            apply(edit)
            assert (
                next(s for s in view()["settings"] if s["name"] == name)["values"]
                == target
            )
            committed = state.read_bytes()
            assert "Mixer changed" in apply(edit, success=False).stderr
            assert state.read_bytes() == committed
        state.write_bytes(opening)
        data = view()
        name = "DAC Filter Playback Enum"
        edit = request(data, name, [0])
        for fault in (
            "locked",
            "wrong-driver",
            "write-failure",
            "readback",
            "inactive",
            "read-only",
        ):
            apply(edit, fault=fault, success=False)
            assert state.read_bytes() == opening
        with state.open("r+b") as owner:
            fcntl.flock(owner, fcntl.LOCK_EX)
            apply(edit, success=False)
            assert state.read_bytes() == opening
        for fault, wanted in (
            ("exit-before-write", opening),
            ("exit-after-write", bytes([0]) + opening[1:]),
        ):
            apply(edit, fault=fault, success=False)
            assert state.read_bytes() == wanted
            assert view()["settings"][0]["values"] == [wanted[0]]
        state.write_bytes(opening)
        assert (
            not view(fault="inactive")["settings"]
            and not view(fault="read-only")["settings"]
        )
        for change in (
            {"name": "Analog Output"},
            {"values": [2]},
            {"values": [0, 1]},
            {"expected": {}},
            {"target": dict(edit["target"], instance="replaced")},
        ):
            apply(dict(edit, **change), success=False)
            assert state.read_bytes() == opening
        coupled = request(data, "Mic Capture Switch", [1])
        apply(request(data, "Line Capture Switch", [0]))
        before = state.read_bytes()
        assert (
            "Mixer changed" in apply(coupled, success=False).stderr
            and state.read_bytes() == before
        )
        (node / "device/uevent").write_text(uevent.replace("1043:835C", "1043:85F4"))
        apply(edit, success=False)
        assert state.read_bytes() == before
        (node / "device/uevent").write_text(uevent)
        retired = lab / ("retired-modified" if modified else "retired-stock")
        node.rename(retired)
        shutil.copytree(retired, node)
        assert view()["target"] != edit["target"]
        apply(edit, success=False)
        assert state.read_bytes() == before
        state.write_bytes(opening)
        if args.panel:
            ui = run(
                [str(root / "scripts/verify-panel.py"), binary, "--virtual-settings"]
            )
            print(ui.stdout.strip())
        print(
            "PASS isolated "
            + ("modified" if modified else "stock")
            + " driver interface: 10 write/readbacks, stereo levels, stale/coupled settings, lock, device identity and error paths"
        )
