#!/usr/bin/python3
"""Check the native tray and session API on an X11 test display with a tray watcher."""
import argparse
from contextlib import ExitStack
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import time
import xml.etree.ElementTree as ET

import dbus
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib

BASE = "org.xonarstudio.Studio"
STATUS = BASE + ".Status1"
PATH = "/org/xonarstudio/Studio/Status"
PROPERTIES = "org.freedesktop.DBus.Properties"
WATCHER = "org.kde.StatusNotifierWatcher"
ITEM = "org.kde.StatusNotifierItem"
FIXTURE = Path(__file__).resolve().parents[1] / "tests/fixtures/stx.json"


def until(check, description, timeout=12):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        ctx = GLib.MainContext.default()
        while ctx.pending():
            ctx.iteration(False)
        result = check()
        if result:
            return result
        time.sleep(0.05)
    raise AssertionError("Timed out waiting for " + description)


def stop(process):
    if process.poll() is None:
        process.terminate()
    process.wait(timeout=12)


class Panel:
    def __init__(self, binary, options, bus, stack, env=None, state="ready"):
        self.service = BASE + (".Mock" if options else "")
        assert not bus.name_has_owner(self.service), f"{self.service} already running"
        self.process = subprocess.Popen([binary, *options], env=env)
        stack.callback(stop, self.process)
        until(lambda: bus.name_has_owner(self.service), "panel name")
        owner = bus.get_name_owner(self.service)
        daemon = dbus.Interface(bus.get_object(dbus.BUS_DAEMON_NAME, dbus.BUS_DAEMON_PATH),
                                dbus.BUS_DAEMON_IFACE)
        assert daemon.GetConnectionUnixProcessID(owner) == self.process.pid
        endpoint = bus.get_object(owner, PATH)
        self.api = dbus.Interface(endpoint, PROPERTIES)
        self.bus = bus
        watcher = bus.get_object(WATCHER, "/StatusNotifierWatcher", follow_name_owner_changes=True)
        self.watcher = dbus.Interface(watcher, PROPERTIES)

        def find_item():
            for addr in self.entries():
                name, _, path = addr.partition("/")
                try:
                    pid = daemon.GetConnectionUnixProcessID(name)
                except dbus.DBusException as error:
                    if error.get_dbus_name() == "org.freedesktop.DBus.Error.NameHasNoOwner":
                        continue
                    raise
                if pid == self.process.pid:
                    return name, "/" + path
            return None

        self.name, self.path = until(find_item, "tray registration for panel PID")
        tray = bus.get_object(self.name, self.path)
        self.item = dbus.Interface(tray, ITEM)
        self.tray = dbus.Interface(tray, PROPERTIES)
        menu = self.tray.Get(ITEM, "Menu")
        self.menu = dbus.Interface(bus.get_object(self.name, menu), "com.canonical.dbusmenu")
        self.window = str(self.tray.Get(ITEM, "WindowId"))
        self.tray_events = set()
        for name in ("NewToolTip", "NewIcon"):
            signal = self.item.connect_to_signal(name, lambda name=name: self.tray_events.add(name))
            stack.callback(signal.remove)
        self.changes = []
        subscription = self.api.connect_to_signal(
            "PropertiesChanged", lambda iface, changes, invalid: self.changes.append((changes, invalid)),
            arg0=STATUS)
        stack.callback(subscription.remove)

        xml = ET.fromstring(endpoint.Introspect(dbus_interface="org.freedesktop.DBus.Introspectable"))
        iface = xml.find(f"interface[@name='{STATUS}']")
        expected = {"Source": "s", "Revision": "t", "State": "s", "CardIds": "as", "SnapshotJson": "s"}
        assert iface is not None and iface.find("method") is None
        props = iface.findall("property")
        assert {p.get("name"): p.get("type") for p in props} == expected
        assert all(p.get("access") == "read" for p in props)
        for name, value in self.api.GetAll(STATUS).items():
            try:
                self.api.Set(STATUS, name, value)
            except dbus.DBusException as error:
                assert error.get_dbus_name() in ("org.freedesktop.DBus.Error.PropertyReadOnly",
                                                 "org.freedesktop.DBus.Error.PropertyReadOnlyError"), error
            else:
                raise AssertionError(f"Unexpected writable property {name}")

        props = until(lambda: self.status(state), "initial " + state + " snapshot")
        snapshot = json.loads(subprocess.check_output([binary, "--snapshot", *options], env=env, timeout=12))
        assert json.loads(props["SnapshotJson"]) == snapshot
        assert list(props["CardIds"]) == [c["id"] for c in snapshot["cards"]]
        assert props["Source"] == ("mock" if options else "live") and props["Revision"] >= 1
        assert snapshot["cards"] and bool(snapshot["errors"]) == (state == "partial")
        assert self.tray.Get(ITEM, "Category") == "Hardware" and self.tray.Get(ITEM, "Status") == "Active"
        tip = self.tray.Get(ITEM, "ToolTip")
        assert tip[2] == ("Xonar Studio (Mock)" if options else "Xonar Studio")
        for card in snapshot["cards"]:
            route = {"Headphones": "Rear headphones", "FP Headphones": "Front headphones"}.get(card["output"], card["output"])
            assert card["id"] in tip[3] and route in tip[3], tip[3]
            for output in (card["session"] or {}).get("outputs", []):
                levels = output["percent"]
                if levels:
                    value = str(levels[0]) if len(set(levels)) == 1 else " / ".join(map(str, levels))
                    assert "Desktop " + value + "%" in tip[3]
        assert self.visible()

    def entries(self):
        return self.watcher.Get(WATCHER, "RegisteredStatusNotifierItems")

    def status(self, state):
        props = self.api.GetAll(STATUS)
        return props if props["State"] == state else None

    def visible(self):
        info = subprocess.check_output(["xwininfo", "-id", self.window], text=True)
        return "Map State: IsViewable" in info

    def click(self, action):
        _, layout = self.menu.GetLayout(0, -1, ["label"])
        choices = {str(fields["label"]).replace("&", ""): i for i, fields, _ in layout[2] if "label" in fields}
        assert action in choices, choices
        self.menu.Event(choices[action], "clicked", dbus.Int32(0, variant_level=1), dbus.UInt32(0))

    def exercise_tray(self):
        self.click("Hide panel")
        until(lambda: not self.visible(), "hidden window")
        self.item.Activate(0, 0)
        until(self.visible, "window restored by primary activation")
        self.click("Hide panel")
        until(lambda: not self.visible(), "second hide")
        self.click("Show panel")
        until(self.visible, "window restored by menu")

    def quit(self):
        self.click("Quit")
        assert self.process.wait(timeout=12) == 0
        until(lambda: not self.bus.name_has_owner(self.service) and self.name + self.path not in self.entries(),
              "service and tray removal")


def replace(path, content):
    temp = path.with_suffix(".new")
    temp.write_text(content)
    temp.replace(path)


def mock_changes(panel, path, report):
    controls = {c["name"]: c for c in report["devices"][0]["controls"]}
    controls["Analog Output"]["value"] = [1]
    controls["Master Playback Switch"]["value"] = [False]
    report["routing"]["nodes"][0]["levels"] = [{"mute": True, "channelVolumes": [0.008, 0.125]}]
    revision = panel.status("ready")["Revision"]
    panel.tray_events.clear()
    replace(path, json.dumps(report))
    changes, invalid = until(lambda: next(((c, i) for c, i in panel.changes if c["Revision"] > revision), None),
                             "mock change signal", 4.5)
    assert not invalid and changes["Revision"] == revision + 1
    assert changes["SnapshotJson"] == panel.api.Get(STATUS, "SnapshotJson")
    card = json.loads(changes["SnapshotJson"])["cards"][0]
    assert card["output"] == "Headphones" and not card["masterOn"]
    sink = card["session"]["outputs"][0]
    assert sink["percent"] == [20, 50] and sink["muted"]
    until(lambda: panel.tray_events == {"NewToolTip", "NewIcon"}, "tray change notifications", 4.5)
    tip = panel.tray.Get(ITEM, "ToolTip")[3]
    assert all(s in tip for s in ("Rear headphones", "Hardware muted", "Desktop 20 / 50%", "Desktop muted")), tip
    assert panel.tray.Get(ITEM, "IconName") == "audio-headphones"
    replace(path, json.dumps(report))
    time.sleep(0.9)
    assert panel.api.Get(STATUS, "Revision") == changes["Revision"]
    for content, state, label in [("{", "unavailable", "Status unavailable"),
                                  (json.dumps({**report, "devices": []}), "no-device", "No Essence STX found"),
                                  (json.dumps(report), "ready", "Rear headphones")]:
        replace(path, content)
        props = until(lambda: panel.status(state), state)
        assert label in panel.tray.Get(ITEM, "ToolTip")[3]
        assert bool(props["CardIds"]) == (state == "ready")
        assert bool(json.loads(props["SnapshotJson"])["cards"]) == (state == "ready")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    parser.add_argument("--live", action="store_true", help="also test the physical STX alongside mock")
    parser.add_argument("--isolated", action="store_true", help="start a private session bus and exercise watcher restart")
    args = parser.parse_args()
    binary = args.binary.resolve()
    DBusGMainLoop(set_as_default=True)
    with tempfile.TemporaryDirectory(prefix="xonar-tray-test-") as directory, ExitStack() as stack:
        if args.isolated:
            daemon = subprocess.Popen(["dbus-daemon", "--session", "--nofork", "--print-address=1"],
                                      stdout=subprocess.PIPE, text=True)
            stack.callback(stop, daemon)
            address = daemon.stdout.readline().strip()
            assert address.startswith("unix:"), "private session bus did not start"
            os.environ["DBUS_SESSION_BUS_ADDRESS"] = address
        bus = dbus.SessionBus()

        def start_watcher():
            process = subprocess.Popen([sys.executable, FIXTURE.parents[1] / "tray-watcher.py"])
            stack.callback(stop, process)
            until(lambda: bus.name_has_owner(WATCHER), "private watcher")
            return process

        watcher = start_watcher() if args.isolated else None
        assert bus.name_has_owner(WATCHER), "Start a tray watcher on the test bus or use --isolated"
        report = json.loads(FIXTURE.read_text())
        path = Path(directory) / "fixture.json"
        replace(path, json.dumps(report))
        mock = Panel(binary, ["--mock-file", path], bus, stack)
        live = Panel(binary, [], bus, stack) if args.live else None
        owner = bus.get_name_owner(mock.service)
        duplicate = subprocess.run([binary, "--mock"], capture_output=True, timeout=12)
        assert duplicate.returncode == 1 and bus.get_name_owner(mock.service) == owner
        mock.click("Hide panel")
        until(lambda: not mock.visible(), "hide before mock changes")
        mock_changes(mock, path, report)
        assert not mock.visible()
        mock.item.Activate(0, 0)
        until(mock.visible, "restore after mock changes")
        if watcher:
            mock.click("Hide panel")
            until(lambda: not mock.visible(), "hide before watcher loss")
            revision = mock.api.Get(STATUS, "Revision")
            stop(watcher)
            until(mock.visible, "window recovery after private watcher loss")
            start_watcher()
            until(lambda: mock.name + mock.path in mock.entries(), "tray re-registration")
            assert mock.api.Get(STATUS, "Revision") == revision
            print("PASS hidden window recovered on watcher loss, tray re-registered with stable status", flush=True)
        mock.exercise_tray()
        mock.quit()
        print("PASS mock registration, read-only API, change signal, tooltip, error/removal/recovery, "
              "duplicate ownership, Hide/Show/Activate/Quit and cleanup", flush=True)
        if live:
            assert not json.loads(live.status("ready")["SnapshotJson"])["mock"]
            live.exercise_tray()
            live.quit()
            print("PASS simultaneous physical STX registration, snapshot and tooltip match, read-only API, "
                  "Hide/Show/Activate/Quit and cleanup", flush=True)
            # Point only this process at a missing socket in our temporary directory.
            env = {**os.environ, "PIPEWIRE_RUNTIME_DIR": directory, "PIPEWIRE_REMOTE": "absent-test-pw"}
            partial = Panel(binary, [], bus, stack, env=env, state="partial")
            assert "Some readings unavailable" in partial.tray.Get(ITEM, "ToolTip")[3]
            partial.quit()
            print("PASS physical STX still visible with partial status on a disconnected test graph", flush=True)


if __name__ == "__main__":
    main()
