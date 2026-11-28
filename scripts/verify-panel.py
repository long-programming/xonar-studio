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
mode.add_argument("--mock-controls", action="store_true", help="exercise guarded controls through the mock window")
mode.add_argument("--live", action="store_true", help="read the physical STX and compare with displayed values")
args = parser.parse_args()
binary = args.binary.resolve()
root = Path(__file__).resolve().parents[1]
desktop = Atspi.get_desktop(0)


class Window:
    def __init__(self, options, env=None):
        self.process = subprocess.Popen([binary, *options], start_new_session=True, env=env)
        self.app = None

    def visible_nodes(self):
        if self.process.poll() is not None:
            raise RuntimeError(f"panel exited early: {self.process.returncode}")
        if self.app is None:
            for i in range(desktop.get_child_count()):
                app = desktop.get_child_at_index(i)
                if app and app.get_process_id() == self.process.pid:
                    self.app = app
                    break
        stack = [self.app] if self.app else []
        while stack:
            node = stack.pop()
            if not node:
                continue
            state = node.get_state_set()
            if state.contains(Atspi.StateType.VISIBLE) and state.contains(Atspi.StateType.SHOWING):
                yield node
            stack.extend(node.get_child_at_index(i) for i in range(node.get_child_count()))

    def names(self):
        return {node.get_name() for node in self.visible_nodes()}

    def click(self, name):
        deadline = time.monotonic() + 10
        while time.monotonic() < deadline:
            for node in self.visible_nodes():
                if node.get_name() == name and node.get_state_set().contains(Atspi.StateType.ENABLED):
                    actions = [node.get_action_name(i).lower() for i in range(node.get_n_actions())]
                    assert actions and node.do_action(actions.index("press") if "press" in actions else 0), name
                    return
            time.sleep(0.025)
        raise AssertionError(f"Button unavailable: {name}")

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
        window.expect("Offline mock", "Speakers", "Graph clock 48 kHz", "-41.5 dB")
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


def control_test(directory):
    import dbus
    fixture = directory / "mock.json"
    original = (root / "tests/fixtures/stx.json").read_bytes()
    fixture.write_bytes(original)
    window = Window(["--mock-file", fixture])
    try:
        window.click("Mock controls…")
        window.expect("Switch to Rear headphones", "Mute master")
        bus = dbus.SessionBus()
        endpoint = bus.get_object("org.xonarstudio.Studio.Mock", "/org/xonarstudio/Studio/Status")
        get = dbus.Interface(endpoint, dbus.PROPERTIES_IFACE).Get

        def card():
            return json.loads(get("org.xonarstudio.Studio.Status1", "SnapshotJson"))["cards"][0]

        def wait_card(predicate):
            deadline = time.monotonic() + 8
            while not predicate(card()):
                assert time.monotonic() < deadline, card()
                time.sleep(0.025)

        def replace_report(report):
            temp = fixture.with_suffix(".next")
            temp.write_text(json.dumps(report))
            temp.replace(fixture)

        def start_for_external_change(button, filter_index=0):
            # Observe the guard engaging on D-Bus. Traversing the complete
            # accessibility tree here can outlast a short transition under strace.
            seed = json.loads(original)
            ctl = {c["name"]: c for c in seed["devices"][0]["controls"]}
            ctl["Master Playback Volume"]["value"] = [255, 255]
            ctl["Master Playback Volume"]["db"]["current_cdb"] = [0, 0]
            ctl["DAC Filter Playback Enum"]["value"] = [filter_index]
            replace_report(seed)
            wait_card(lambda c: c["masterOn"] and c["masterCdb"] == [0, 0])
            window.click(button)
            wait_card(lambda c: not c["masterOn"])

        def apply_setting(button, observed, *, muted=False):
            window.click(button)
            wait_card(observed)
            window.expect("Applied. Master remains muted." if muted else "Applied.", absent=("Cancel transition",))
            assert card()["masterOn"] == (not muted)

        window.click("DAC")
        apply_setting("Select Slow Roll-off filter", lambda c: c["filter"] == "Slow Roll-off")
        apply_setting("Enable de-emphasis", lambda c: c["deemphasis"])
        window.click("Monitoring")
        apply_setting("Set analog monitor to −6 dB", lambda c: c["inputMonitors"]["analog"]["levelCdb"] == -600)
        apply_setting("Enable analog monitor", lambda c: c["inputMonitors"]["analog"]["enabled"], muted=True)
        apply_setting("Unmute master", lambda c: c["masterOn"])
        apply_setting("Set analog monitor to 0 dB", lambda c: c["inputMonitors"]["analog"]["levelCdb"] == 0, muted=True)
        apply_setting("Enable digital monitor", lambda c: c["inputMonitors"]["digital"]["enabled"], muted=True)
        assert card()["inputMonitors"]["analog"]["enabled"]
        apply_setting("Set digital monitor to −6 dB", lambda c: c["inputMonitors"]["digital"]["levelCdb"] == -600, muted=True)
        apply_setting("Disable analog monitor", lambda c: not c["inputMonitors"]["analog"]["enabled"], muted=True)
        assert card()["inputMonitors"]["digital"] == {"enabled": True, "levelCdb": -600}
        window.click("Disable digital monitor")
        window.click("Cancel transition")
        window.expect("Transition cancelled. Master remains muted.")
        stopped = card()
        time.sleep(0.35)
        assert card() == stopped and not stopped["masterOn"] and fixture.read_bytes() == original

        window.click("DAC")
        start_for_external_change("Select Sharp Roll-off filter", filter_index=1)
        report = json.loads(original)
        mixer = {c["name"]: c for c in report["devices"][0]["controls"]}
        mixer["DAC Filter Playback Enum"]["value"] = [1]
        mixer["Digital Input Monitor Playback Switch"]["value"] = [True]
        replace_report(report)
        window.expect("Transition stopped by an external change.")
        time.sleep(0.35)
        assert card()["filter"] == "Slow Roll-off" and not card()["deemphasis"]
        assert card()["inputMonitors"]["digital"] == {"enabled": True, "levelCdb": 0}
        temp = fixture.with_suffix(".next")
        temp.write_bytes(original)
        temp.replace(fixture)
        window.expect("External mock status received.")
        window.click("Output")
        window.click("Switch to Rear headphones")
        window.expect("Applied.", "Select gain 32-64 ohms")
        assert card()["output"] == "Headphones" and card()["session"]["routes"] == ["rear-headphones"]
        window.click("Select gain 32-64 ohms")
        window.expect("Applied. Master remains muted.", "Unmute master")
        assert card()["gain"] == "32-64 ohms" and not card()["masterOn"]
        window.click("Unmute master")
        window.expect("Applied.", "Mute master")
        assert card()["masterOn"]
        window.click("Mute master")
        window.expect("Master muted.", "Unmute master")
        assert not card()["masterOn"]
        window.click("Switch to Front headphones")
        window.click("Cancel transition")
        window.expect("Transition cancelled. Master remains muted.")
        stopped = card()
        time.sleep(0.4)
        assert not stopped["masterOn"] and card() == stopped
        assert fixture.read_bytes() == original
        target = "Switch to Speakers" if stopped["output"] != "Speakers" else "Switch to Rear headphones"
        window.click(target)
        window.click("Close")
        window.click("Mock controls…")
        window.expect("Transition cancelled. Master remains muted.")
        stopped = card()
        assert not stopped["masterOn"]

        # A different writer publishes a full report while the output guard is engaged.
        start_for_external_change("Switch to Rear headphones")
        report = json.loads(original)
        mixer = {c["name"]: c for c in report["devices"][0]["controls"]}
        mixer["Analog Output"]["value"] = [2]
        mixer["Master Playback Switch"]["value"] = [False]
        mixer["Master Playback Volume"]["value"] = [143, 151]
        mixer["Master Playback Volume"]["db"]["current_cdb"] = [-5600, -5200]
        replace_report(report)
        window.expect("Transition stopped by an external change.", "Unmute master")
        time.sleep(0.4)
        assert card()["output"] == "FP Headphones" and card()["masterCdb"] == [-5600, -5200]
        assert not card()["masterOn"]
        print("PASS rendered DAC, de-emphasis, independent monitor switches and levels, output, gain, D-Bus readback, "
              "cancel, fixture preservation and external change during switching")
    finally:
        window.close()


if args.private_graph:
    private_graph_test()
elif args.mock_controls:
    with tempfile.TemporaryDirectory(prefix="xonar-guard-test-") as scratch:
        control_test(Path(scratch))
elif args.live:
    live_test()
else:
    with tempfile.TemporaryDirectory(prefix="xonar-panel-test-") as scratch:
        mock_test(Path(scratch))
