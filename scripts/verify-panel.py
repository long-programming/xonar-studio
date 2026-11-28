#!/usr/bin/python3
"""Exercise the rendered Kirigami window through AT-SPI on a test display."""
import argparse
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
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
mode.add_argument("--virtual-gain", action="store_true", help="exercise per-jack recall in the isolated ALSA test")
mode.add_argument("--virtual-settings", action="store_true", help="exercise Apply and Reset inside the isolated ALSA test only")
mode.add_argument("--profiles", action="store_true", help="exercise the profile library and native file pickers offline")
mode.add_argument("--mock-controls", action="store_true", help="exercise guarded controls through the mock window")
mode.add_argument("--live", action="store_true", help="read the physical STX and compare with displayed values")
args = parser.parse_args()
binary = args.binary.resolve()
root = Path(__file__).resolve().parents[1]
# get_desktop() can abort the process if implicit initialization fails.
# Explicit initialization opens the connection that the UI checks will use.
if Atspi.init() not in (0, 1):
    print("SKIP rendered panel verification: AT-SPI accessibility bus unavailable.", file=sys.stderr)
    sys.exit(77)
desktop = Atspi.get_desktop(0)
if desktop is None:
    print("SKIP rendered panel verification: AT-SPI desktop unavailable.", file=sys.stderr)
    sys.exit(77)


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
    expected = ["Live hardware", route, "Kernel module " + card["driver"],
                "ALSA / PCI " + card["id"] + " · " + card["slot"]]
    if card["session"]:
        expected.extend(["Profile " + " · ".join(card["session"]["profiles"]),
                         "Output route " + " · ".join(card["session"]["routes"])])
    window = Window([])
    try:
        window.expect(*expected)
        window.click("Hardware settings…")
        window.expect("Hardware setting", "Linux 7.0 driver default · Sharp Roll-off", "Reset…", "Apply")
        observation = json.loads(subprocess.check_output([binary, "--observe"]))
        selected = next(c for c in observation["cards"] if c["slot"] == card["slot"])
        if selected.get("gainContext"):
            window.click("Headphone gain…")
            window.expect("Headphones 1 · Rear jack", "Headphones 2 · Front-panel jack")
            print("PASS read-only inspection of both live headphone preferences")
        print("PASS read-only inspection of the live hardware editor and driver default")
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
                window.expect("Live hardware", "Graph clock 48 kHz")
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


def profile_test(directory):
    import dbus
    fixture = directory / "input.json"
    original = (root / "tests/fixtures/stx.json").read_bytes()
    fixture.write_bytes(original)
    data = directory / "data"
    sample = root / "examples/hd598-mock.json"
    draft = json.loads(sample.read_text())
    export = directory / "exported.json"
    window = Window(["--mock-file", fixture], env={**os.environ, "XDG_DATA_HOME": str(data)})
    try:
        window.click("Mock controls…")
        window.click("Profiles and limits…")
        window.expect("Headphone profiles", "Apply limits only", "Profile library opened.")
        assert not data.joinpath("xonar-studio").exists()
        bus = dbus.SessionBus()
        endpoint = bus.get_object("org.xonarstudio.Studio.Mock", "/org/xonarstudio/Studio/Status")
        get = dbus.Interface(endpoint, dbus.PROPERTIES_IFACE).Get

        def card():
            return json.loads(get("org.xonarstudio.Studio.Status1", "SnapshotJson"))["cards"][0]

        def choose(button, path, accept):
            window.click(button)
            deadline = time.monotonic() + 10
            while time.monotonic() < deadline:
                fields = [n for n in window.visible_nodes() if n.get_name().lower().strip(": ") == "file name"
                          and n.get_state_set().contains(Atspi.StateType.EDITABLE)]
                if fields:
                    assert fields[0].set_text_contents(str(path))
                    break
                time.sleep(0.05)
            else:
                raise AssertionError(f"File name field unavailable: {sorted(window.names())}")
            window.click(accept)

        baseline = card()
        choose("Import…", sample, "Open")
        window.expect("Imported for review.")
        assert card() == baseline and not (data / "xonar-studio").exists()
        for label, key in [("Speaker limit", "speakers"), ("Rear headphone limit", "rear_headphones"),
                           ("Front headphone limit", "front_headphones")]:
            control = next(n for n in window.visible_nodes() if n.get_name() == label)
            actions = [control.get_action_name(i).lower() for i in range(control.get_n_actions())]
            assert control.do_action(actions.index("decrease"))
            draft["limits_cdb"][key] -= 50
            assert control.get_current_value() == draft["limits_cdb"][key]
        window.click("Save profile")
        window.expect("Profile saved.")
        library = data / "xonar-studio/headphone-profiles.json"
        assert json.loads(library.read_text())["profiles"] == [draft]
        choose("Export…", export, "Save")
        window.expect("Profile exported.")
        assert json.loads(export.read_text()) == draft and card() == baseline
        window.click("Apply profile")
        window.expect("Applied. Master remains muted.", absent=("Cancel change",))
        observed = card()
        assert observed["output"] == draft["output"] and observed["gain"] == draft["gain"]
        assert not observed["masterOn"] and observed["masterCdb"] == [-5050, -5050]
        window.expect("Profile " + draft["name"] + " · Current route limit -50.5 dB")
        window.click("Apply profile")
        window.click("Cancel change")
        window.expect("Transition cancelled. Master remains muted.")
        assert not card()["masterOn"]
        window.click("Apply limits only")
        window.expect("Applied. Master remains muted.", absent=("Cancel change",))
        window.click("Remove…")
        window.expect("Remove saved profile?")
        window.click("Yes")
        window.expect("Profile removed from library.")
        assert json.loads(library.read_text())["profiles"] == []
        assert fixture.read_bytes() == original
        report = json.loads(original)
        ctl = next(c for c in report["devices"][0]["controls"] if c["name"] == "DAC Filter Playback Enum")
        ctl["value"] = [1]
        temp = fixture.with_suffix(".next")
        temp.write_text(json.dumps(report))
        temp.replace(fixture)
        window.expect("Mock source changed. Reopen profiles to apply to the current card.")
        assert all(not n.get_state_set().contains(Atspi.StateType.ENABLED) for n in window.visible_nodes()
                   if n.get_name() in ("Apply profile", "Apply limits only"))
        print("PASS native import/export, saved library, read-only preview, profile and limits application, "
              "interruption, deletion and stale editor on external change")
    finally:
        window.close()


def virtual_gain_test():
    state = Path("/mnt/state")
    if Path("/dev/snd").exists() or os.environ.get("LD_PRELOAD") != "/mnt/virtual.so" or not state.is_file():
        sys.exit("Virtual gain test requires verify-hardware-settings.py --panel")
    root = state.parent
    graph_path = root / "graph.json"
    graph = json.loads(graph_path.read_bytes())
    route = graph[1]["info"]["params"]["Route"][0]
    route["props"] = {"mute": False, "channelVolumes": [0.008, 0.125]}
    routes = ["speaker", "headphones-1", "headphones-2"]
    pcm = root / "asound/card23/pcm0p/sub0/hw_params"
    original = state.read_bytes()
    labels = ["< 32 ohms", "32-64 ohms", "64-300 ohms", "300-600 ohms"]
    rear = "Headphones 1 · Rear jack"
    front = "Headphones 2 · Front-panel jack"

    def notify():
        tmp = graph_path.with_suffix(".next")
        tmp.write_text(json.dumps(graph))
        tmp.replace(graph_path)

    def output(mixer, desktop=None):
        with state.open("r+b") as f:
            f.seek(20)
            f.write(bytes([mixer]))
        route["name"] = "analog-output;output-" + routes[mixer if desktop is None else desktop]
        notify()

    def check(jack, band):
        expected = original[:20] + bytes([jack, 0, band, 0])
        deadline = time.monotonic() + 10
        while state.read_bytes() != expected and time.monotonic() < deadline:
            time.sleep(0.04)
        assert state.read_bytes() == expected, (jack, band, state.read_bytes(), sorted(window.names()))
        assert json.loads(graph_path.read_bytes()) == graph

    def editor(w):
        w.click("Hardware settings…")
        w.click("Headphone gain…")
        w.expect(rear, front)

    def save(w, jack, label):
        w.click("Choose band for " + jack)
        w.click(label)
        w.click("Save band for " + jack)

    output(0)
    window = Window([])
    try:
        editor(window)
        save(window, rear, labels[2])
        save(window, front, labels[1])
        check(0, 0)
        output(1)
        window.expect("Headphone gain applied and verified.")
        check(1, 2)
        output(2)
        check(2, 1)
        window.expect("Active gain · Headphones 2 · " + labels[1])
        save(window, front, labels[0])
        check(2, 0)
        # An in-place change by another mixer is respected on this route.
        with state.open("r+b") as f:
            f.seek(22)
            f.write(bytes([1]))
        notify()
        window.expect("Active gain · Headphones 2 · " + labels[1])
        check(2, 1)
        # The hardware side changes first. An unsettled KDE route cannot recall.
        output(1, 2)
        window.expect("Waiting for KDE and the mixer to agree on the output.")
        check(1, 1)
        # ACP can also publish an empty active Route during the switch.
        graph[1]["info"]["params"]["Route"] = []
        notify()
        window.expect("Waiting for KDE and the mixer to agree on the output.", "Output route Unavailable")
        graph[1]["info"]["params"]["Route"] = [route]
        # Start playback precisely after the GUI saw idle and the writer
        # locked the gain, before its final PCM check.
        marker = root / "start-playback-on-gain-lock"
        marker.touch()
        output(1)
        window.expect("Higher gain will apply when playback closes.")
        assert not marker.exists() and pcm.read_text().startswith("rate:")
        check(1, 1)
        # The hardware can already show Speaker while KDE still shows the
        # previous jack. Observe that intermediate state before completing the switch.
        output(0, 1)
        window.expect("Active output · Speaker", "Output route analog-output;output-headphones-1",
                      "Waiting for KDE and the mixer to agree on the output.")
        output(0)
        window.expect("Active output · Speaker", "Output route analog-output;output-speaker")
        pcm.write_text("closed\n")
        notify()
        window.expect("Playback PCM Closed", "Active output · Speaker", "Output route analog-output;output-speaker")
        check(0, 1)
        pcm.write_text("rate: 48000\n")
        output(1)
        window.expect("Higher gain will apply when playback closes.")
        # A different mixer can supersede a queued increase before playback closes.
        with state.open("r+b") as f:
            f.seek(22)
            f.write(bytes([0]))
        notify()
        window.expect("Gain changed externally. Recall skipped.")
        pcm.write_text("closed\n")
        notify()
        window.expect("Playback PCM Closed", "Gain changed externally. Recall skipped.")
        check(1, 0)
        output(0)
        window.expect("Active output · Speaker", "Output route analog-output;output-speaker")
        pcm.write_text("rate: 48000\n")
        output(1)
        window.expect("Higher gain will apply when playback closes.")
        pcm.write_text("closed\n")
        notify()
        check(1, 2)
        output(2)
        check(2, 0)
    finally:
        window.close()
    # Relaunch on a configured jack with an externally selected band. Initial
    # discovery must be read-only even though this jack has a stored preference.
    with state.open("r+b") as f:
        f.seek(22)
        f.write(bytes([3]))
    window = Window([])
    try:
        editor(window)
        check(2, 3)
        output(1)
        check(1, 2)
        output(2)
        check(2, 0)
        window.expect("Active gain · Headphones 2 · " + labels[0])
        save(window, front, "Leave gain unchanged")
        window.expect("Saved band cleared.")
        output(1)
        check(1, 2)
        output(2)
        window.expect("Active gain · Headphones 2 · " + labels[2])
        check(2, 2)
        print("PASS per-jack preferences, manual gain, KDE recall, speakers, persistence, startup, "
              "external gain, unsettled routes, deferred and interrupted increases, and forget")
    finally:
        window.close()


if args.private_graph:
    private_graph_test()
elif args.profiles:
    with tempfile.TemporaryDirectory(prefix="xonar-profile-ui-") as scratch:
        profile_test(Path(scratch))
elif args.mock_controls:
    with tempfile.TemporaryDirectory(prefix="xonar-guard-test-") as scratch:
        control_test(Path(scratch))
elif args.virtual_gain:
    virtual_gain_test()
elif args.virtual_settings:
    state = Path("/mnt/state")
    if Path("/dev/snd").exists() or os.environ.get("LD_PRELOAD") != "/mnt/virtual.so" or not state.is_file():
        sys.exit("Virtual settings test requires verify-hardware-settings.py --panel")
    window = Window([])
    try:
        before = state.read_bytes()
        assert before[0] == 1
        window.click("Hardware settings…")
        window.expect("Linux 7.0 driver default · Sharp Roll-off")
        window.click("Reset…")
        window.click("Use driver default")
        assert state.read_bytes() == before
        window.click("Apply")
        window.expect("Applied and verified on the mixer.")
        assert state.read_bytes() == bytes([0]) + before[1:]
        blocked = state.with_name("reader-unavailable")
        blocked.touch()
        try:
            window.expect("No editable settings available")
        finally:
            blocked.unlink()
        window.expect("Linux 7.0 driver default · Sharp Roll-off")
        window.click("Reset…")
        window.click("When opened · Slow Roll-off")
        window.click("Apply")
        deadline = time.monotonic() + 6
        while state.read_bytes() != before and time.monotonic() < deadline:
            time.sleep(0.05)
        assert state.read_bytes() == before
        print("PASS rendered hardware editor, staged driver default, Apply and recall of the opening value")
    finally:
        window.close()
elif args.live:
    live_test()
else:
    with tempfile.TemporaryDirectory(prefix="xonar-panel-test-") as scratch:
        mock_test(Path(scratch))
