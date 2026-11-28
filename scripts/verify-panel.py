#!/usr/bin/python3
"""Exercise the rendered Kirigami window through AT-SPI on a test display."""
import argparse
import json
import os
from pathlib import Path
import signal
import subprocess
import tempfile
import time
import uuid

import gi
gi.require_version("Atspi", "2.0")
from gi.repository import Atspi

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("binary", type=Path)
mode = parser.add_mutually_exclusive_group()
mode.add_argument("--private-graph", action="store_true", help="exercise graph events on a new private server alongside read-only STX discovery")
mode.add_argument("--live", action="store_true", help="read the physical STX and compare with displayed values")
args = parser.parse_args()
binary = args.binary.resolve()
root = Path(__file__).resolve().parents[1]
desktop = Atspi.get_desktop(0)


class Window:
    def __init__(self, options, env=None):
        self.process = subprocess.Popen([binary, *options], start_new_session=True, env=env)
        self.app = None

    def names(self):
        if self.process.poll() is not None:
            raise RuntimeError(f"panel exited early: {self.process.returncode}")
        if self.app is None:
            for i in range(desktop.get_child_count()):
                app = desktop.get_child_at_index(i)
                if app and app.get_process_id() == self.process.pid:
                    self.app = app
                    break
        names = set()
        stack = [self.app] if self.app else []
        while stack:
            node = stack.pop()
            if not node:
                continue
            state = node.get_state_set()
            if state.contains(Atspi.StateType.VISIBLE) and state.contains(Atspi.StateType.SHOWING):
                names.add(node.get_name())
            stack.extend(node.get_child_at_index(i) for i in range(node.get_child_count()))
        return names

    def expect(self, *wanted, timeout=12, absent=()):
        start = time.monotonic()
        while time.monotonic() - start < timeout:
            names = self.names()
            if set(wanted) <= names and set(absent).isdisjoint(names):
                return time.monotonic() - start
            time.sleep(0.05)
        raise AssertionError(f"wanted {wanted}, absent {absent}, visible {sorted(names)}")

    def close(self):
        # Tests own this process group, including the graph monitor and snapshot worker.
        if self.process.poll() is None:
            os.killpg(self.process.pid, signal.SIGTERM)
        self.process.wait(timeout=10)


def mock_test(directory):
    baseline = json.loads((root / "tests/fixtures/stx.json").read_text())
    file = directory / "fixture.json"

    def replace(content):
        tmp = directory / "next.json"
        tmp.write_text(content)
        tmp.replace(file)

    replace(json.dumps(baseline))
    window = Window(["--mock-file", file])
    try:
        window.expect("Offline mock · Read-only", "Speakers", "Graph clock 48 kHz", "-41.5 dB")
        dev = baseline["devices"][0]
        controls = {c["name"]: c for c in dev["controls"]}
        controls["Analog Output"]["value"] = [1]
        controls["Master Playback Switch"]["value"] = [False]
        controls["Master Playback Volume"]["value"] = [229, 229]
        controls["Master Playback Volume"]["db"]["current_cdb"] = [-1300, -1300]
        graph = baseline["routing"]
        graph["devices"][0]["parameters"]["Route"] = [{"direction": "Output", "description": "Rear test route"}]
        graph["nodes"][0]["state"] = "running"
        graph["nodes"][0]["levels"] = [{"mute": True, "channelVolumes": [0.008, 0.125]}]
        replace(json.dumps(baseline))
        delay = window.expect("Rear headphones", "-13.0 dB", "Master mute On", "Desktop mute On",
                              "Desktop volume 20 / 50%", "Output route Rear test route", "Sink Running · Default",
                              timeout=4.5, absent=("Speakers",))
        replace("{")
        window.expect("Status unavailable", absent=("Rear headphones",))
        baseline["devices"] = []
        replace(json.dumps(baseline))
        window.expect("No Essence STX found", absent=("Status unavailable", "Rear headphones"))
        baseline["devices"] = [dev]
        replace(json.dumps(baseline))
        window.expect("Rear headphones", "Desktop mute On")
        print(f"PASS mock UI: route, asymmetric volume, mute and sink update ({delay:.2f}s), invalid fixture, removal, recovery")
    finally:
        window.close()


def live_test():
    snapshot = json.loads(subprocess.check_output([binary, "--snapshot"]))
    if not snapshot["cards"] or snapshot["errors"]:
        raise RuntimeError(f"live STX verification needs a readable device and graph: {snapshot['errors']}")
    card = snapshot["cards"][0]
    route = {"Headphones": "Rear headphones", "FP Headphones": "Front headphones"}.get(card["output"], card["output"])
    expected = ["Live hardware · Read-only", route, "Kernel module " + card["driver"],
                "ALSA / PCI " + card["id"] + " · " + card["slot"]]
    if card["session"]:
        expected.extend(["Profile " + " · ".join(card["session"]["profiles"]),
                         "Output route " + " · ".join(card["session"]["routes"])])
    window = Window([])
    try:
        window.expect(*expected)
        print("PASS live UI: displayed STX identity, driver, hardware output and session match the read-only snapshot")
    finally:
        window.close()


def private_graph_test():
    # This daemon has no hardware nodes, ALSA module or session manager.
    # Both the unique remote name and socket directory are explicit on every write.
    with tempfile.TemporaryDirectory(prefix="xonar-pw-", dir="/tmp") as directory:
        remote = "lab-" + uuid.uuid4().hex[:12]
        config = Path(directory) / "lab.conf"
        config.write_text(
            "context.properties = { core.daemon = true core.name = " + remote +
            " support.dbus = false default.clock.rate = 48000 }\n"
            "context.modules = [ { name = libpipewire-module-protocol-native } "
            "{ name = libpipewire-module-metadata } { name = libpipewire-module-access } ]\n"
        )
        env = {**os.environ, "PIPEWIRE_RUNTIME_DIR": directory, "PIPEWIRE_REMOTE": remote}
        daemon = subprocess.Popen(["pipewire", "-c", "lab.conf"], env={**env, "PIPEWIRE_CONFIG_DIR": directory})
        try:
            deadline = time.monotonic() + 5
            while not (Path(directory) / remote).is_socket():
                if daemon.poll() is not None or time.monotonic() > deadline:
                    raise RuntimeError("private server did not start")
                time.sleep(0.05)
            objects = json.loads(subprocess.check_output(["pw-dump", "-r", remote, "-N"], env=env, timeout=5))
            cores = [v["info"]["name"] for v in objects if v["type"].endswith(":Core")]
            if cores != [remote] or any(v["type"].endswith((":Device", ":Node")) for v in objects):
                raise RuntimeError("private server identity or hardware isolation check failed")
            window = Window([], env)
            try:
                window.expect("Live hardware · Read-only", "Graph clock 48 kHz")
                timings = []
                for rate, label in [(44100, "44.1"), (96000, "96"), (48000, "48")]:
                    subprocess.run(["pw-metadata", "-r", remote, "-n", "settings", "0", "clock.rate", str(rate)],
                                   env=env, timeout=4, check=True, stdout=subprocess.DEVNULL)
                    timings.append(window.expect("Graph clock " + label + " kHz", timeout=3.5))
                print("PASS private PipeWire events: three visible clock changes in " +
                      ", ".join(f"{t:.2f}s" for t in timings))
            finally:
                window.close()
        finally:
            daemon.terminate()
            daemon.wait(timeout=5)


if args.private_graph:
    private_graph_test()
elif args.live:
    live_test()
else:
    with tempfile.TemporaryDirectory(prefix="xonar-panel-test-") as scratch:
        mock_test(Path(scratch))
