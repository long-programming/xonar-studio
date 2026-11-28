#!/usr/bin/python3
"""Exercise process interruption, fixture replacement and stale commands on the mock worker."""
import argparse
import json
import os
from contextlib import contextmanager
from pathlib import Path
import select
import subprocess
import tempfile

FIXTURE = Path(__file__).resolve().parents[1] / "tests/fixtures/stx.json"
PHASES = ["Attenuating", "Switching", "Checking readback", "Restoring bounded level", "Checking final level"]


class Worker:
    def __init__(self, binary, fixture):
        self.process = subprocess.Popen([binary, "--mock-worker", fixture], stdin=subprocess.PIPE,
                                        stdout=subprocess.PIPE, text=True)
        self.receive()

    def receive(self):
        assert select.select([self.process.stdout], [], [], 8)[0], "worker reply timed out"
        line = self.process.stdout.readline()
        assert line, "worker exited before reply"
        self.state = json.loads(line)
        return self.state

    def send(self, op, **fields):
        self.process.stdin.write(json.dumps({"op": op, **fields}) + "\n")
        self.process.stdin.flush()
        return self.receive()

    def start(self, kind, value):
        card = self.state["snapshot"]["cards"][0]
        return self.send("request", revision=self.state["revision"], generation=self.state["generation"],
                         slot=card["slot"], id=card["id"], action={"kind": kind, "value": value})

    def advance(self, phase):
        for _ in range(40):
            if self.state["phase"] == phase:
                return
            assert self.state["phase"], self.state["message"]
            self.send("step", revision=self.state["revision"])
        raise AssertionError("unreached phase " + phase)


@contextmanager
def running(binary, fixture):
    worker = Worker(binary, fixture)
    try:
        yield worker
    finally:
        worker.process.stdin.close()
        worker.process.wait(timeout=5)
        worker.process.stdout.close()


def replace(path, data):
    tmp = path.with_suffix(".next")
    tmp.write_bytes(data)
    tmp.replace(path)


def check(binary, directory):
    fixture = directory / "mock.json"
    original = FIXTURE.read_bytes()
    actions = [("output", "Headphones")]
    for control, target in [("filter", "Slow Roll-off"), ("deemphasis", True),
                            ("analogMonitor", True), ("digitalMonitor", True),
                            ("analogMonitorLevel", -600), ("digitalMonitorLevel", -600)]:
        actions.append(("setting", {"control": control, "value": target}))

    for kind, value in actions:
        changed = json.loads(original)
        mixer = {c["name"]: c for c in changed["devices"][0]["controls"]}
        mixer["Analog Output"]["value"] = [2]
        mixer["Headphones Impedance Playback Enum"]["value"] = [3]
        mixer["Master Playback Switch"]["value"] = [False]
        mixer["Master Playback Volume"]["value"] = [152, 137]
        mixer["Master Playback Volume"]["db"]["current_cdb"] = [-5150, -5900]
        # Independently replace all new readings. For the pending control, supply
        # the opposite value so a stale apply would be visible in the snapshot.
        pending = value["control"] if kind == "setting" else None
        mixer["DAC Filter Playback Enum"]["value"] = [int(pending != "filter")]
        mixer["De-emphasis Playback Switch"]["value"] = [pending != "deemphasis"]
        for source in ("analog", "digital"):
            prefix = source.capitalize() + " Input Monitor Playback "
            mixer[prefix + "Switch"]["value"] = [pending != source + "Monitor"]
            level = 0 if pending == source + "MonitorLevel" else -600
            mixer[prefix + "Volume"]["value"] = [1 + level // 600]
            mixer[prefix + "Volume"]["db"]["current_cdb"] = [level]
        graph = changed["routing"]["devices"][0]["parameters"]
        graph["Route"] = [graph["EnumRoute"][2]]
        replacement = json.dumps(changed).encode()
        replace(fixture, replacement)
        external = json.loads(subprocess.check_output([binary, "--snapshot", "--mock-file", fixture], timeout=8))
        for phase in PHASES:
            replace(fixture, original)
            with running(binary, fixture) as w:
                baseline = w.state["snapshot"]
                w.start(kind, value)
                w.advance(phase)
                assert not w.state["snapshot"]["cards"][0]["masterOn"]
                w.process.kill()
            assert fixture.read_bytes() == original
            with running(binary, fixture) as w:
                assert w.state["phase"] is None and w.state["snapshot"] == baseline
                w.start(kind, value)
                w.advance(phase)
                revision, generation = w.state["revision"], w.state["generation"]
                replace(fixture, json.dumps(json.loads(original), separators=(",", ":")).encode())
                assert w.send("refresh")["revision"] == revision
                replace(fixture, replacement)
                result = w.send("step", revision=revision)
                assert result["phase"] is None and "external change" in result["message"]
                assert result["snapshot"] == external
                card = external["cards"][0]
                for stale in [{"kind": kind, "value": value}, {"kind": "mute", "value": False}]:
                    w.send("request", revision=revision, generation=generation, slot=card["slot"], id=card["id"],
                           action=stale)
                    assert w.state["snapshot"] == external and w.state["phase"] is None
                    assert "state changed" in w.state["message"]
                assert w.send("step", revision=revision)["snapshot"] == external
                assert fixture.read_bytes() == replacement
    print("PASS worker kill/restart, equivalent rewrite, external replacement and stale commands "
          "for all seven actions at each of five phases")

    replace(fixture, original)
    with running(binary, fixture) as w:
        w.start("output", "FP Headphones")
        w.advance("Checking final level")
        revision, generation = w.state["revision"], w.state["generation"]
        fixture.unlink()
        assert not w.send("step", revision=revision)["snapshot"]["cards"]
        assert w.state["phase"] is None and w.state["snapshot"]["errors"]
        replace(fixture, b"{")
        assert not w.send("refresh")["choices"]
        changed = json.loads(original)
        changed["devices"][0]["card"]["id"] = "STX_1"
        replace(fixture, json.dumps(changed).encode())
        returned = w.send("refresh")["snapshot"]
        assert returned["cards"][0]["id"] == "STX_1" and w.state["phase"] is None
        w.send("request", revision=revision, generation=generation, id="STX", slot="0000:02:04.0",
               action={"kind": "mute", "value": True})
        assert w.state["snapshot"] == returned and w.state["phase"] is None
    replace(fixture, original)
    with running(binary, fixture) as w:
        w.start("setting", {"control": "deemphasis", "value": True})
        w.advance("Checking readback")
        old_revision = w.state["revision"]
        changed = json.loads(original)
        controls = changed["devices"][0]["controls"]
        switch = next(c for c in controls if c["name"] == "De-emphasis Playback Switch")
        switch["info"]["writable"] = False
        changed["devices"][0]["controls"] = [c for c in controls if "Digital Input Monitor" not in c["name"]]
        replace(fixture, json.dumps(changed).encode())
        result = w.send("step", revision=old_revision)
        card = result["snapshot"]["cards"][0]
        assert result["phase"] is None and not card["deemphasis"]
        assert not result["choices"][card["slot"]]["deemphasis"]
        assert card["inputMonitors"]["digital"] == {"enabled": None, "levelCdb": None}
        assert result["choices"][card["slot"]]["filters"] == ["Sharp Roll-off", "Slow Roll-off"]
        assert w.start("setting", {"control": "deemphasis", "value": True})["phase"] is None
        assert w.state["snapshot"] == result["snapshot"]
    print("PASS disappearance, malformed source and replacement card at the same slot discard pending work")


def verify_profiles(binary, directory):
    fixture = directory / "mock.json"
    original = FIXTURE.read_bytes()
    replace(fixture, original)
    portable = directory / "headphones.json"
    library = directory / "data/xonar-studio/headphone-profiles.json"
    profile = {"schema_version": 1, "device": "xonar-essence-stx", "name": "HD 598 · desk",
               "output": "FP Headphones", "gain": "32-64 ohms", "impedance_ohms": 50,
               "limits_cdb": {"speakers": -2100, "rear_headphones": -5000, "front_headphones": -4750}}

    def files(worker, operation, **kwargs):
        return worker.send("library", action={"operation": operation, **kwargs})

    def options(worker):
        return next(iter(worker.state["choices"].values()))

    with running(binary, fixture) as w:
        baseline = w.state["snapshot"]
        assert files(w, "list")["profiles"] == [] and not library.exists()
        result = files(w, "export", path=str(portable), profile=profile)
        assert result["message"] == "Profile exported." and json.loads(portable.read_text()) == profile
        assert files(w, "import", path=str(portable))["openedProfile"] == profile
        assert w.state["snapshot"] == baseline and not library.exists()
        files(w, "save", profile=profile)
        assert w.state["profiles"] == [profile] and library.is_file()
        assert w.state["openedSaved"] and not w.state["phase"]
        unchanged = library.read_bytes()
        for bad in ({**profile, "schema_version": 2}, {**profile, "device": "stx-ii"},
                    {**profile, "gain": "automatic"}, {**profile, "output": "Speakers"},
                    {**profile, "impedance_ohms": 0}, {**profile, "unknown": 2},
                    {**profile, "name": " "}, {**profile, "name": "ü"*41},
                    {**profile, "limits_cdb": {**profile["limits_cdb"], "speakers": -3025}},
                    {**profile, "limits_cdb": {**profile["limits_cdb"], "front_headphones": 50}},
                    {**profile, "limits_cdb": {"speakers": -6000}}):
            portable.write_text(json.dumps(bad))
            for reply in [files(w, "import", path=str(portable)), w.start("profile", bad)]:
                assert reply["openedProfile"] is None and reply["phase"] is None and reply["snapshot"] == baseline
            assert library.read_bytes() == unchanged
        for invalid in [b"{", b" " * 16385, original]:
            portable.write_bytes(invalid)
            assert not files(w, "import", path=str(portable))["openedProfile"]
            assert portable.read_bytes() == invalid and library.read_bytes() == unchanged
        assert "Cannot export" in files(w, "export", path=str(fixture), profile=profile)["message"]
        assert "can be replaced" in files(w, "export", path=str(fixture), profile=profile, replace=True)["message"]
        portable.write_text(json.dumps(profile))
        updated = {**profile, "name":"Exported revision"}
        assert files(w, "export", path=str(portable), profile=updated, replace=True)["message"] == "Profile exported."
        assert json.loads(portable.read_text()) == updated
        assert fixture.read_bytes() == original
        with running(binary, fixture) as other:
            assert files(other, "list")["profiles"] == [profile]
            modified = {**profile, "impedance_ohms": 51}
            assert files(other, "save", profile=modified, previous=profile)["openedProfile"] == modified
            assert not files(w, "save", profile={**profile, "gain": "300-600 ohms"}, previous=profile)["openedProfile"]
            assert files(w, "delete", profile=profile)["profiles"] == [modified]
            assert files(other, "delete", profile=modified)["profiles"] == []
        assert files(w, "save", profile=profile)["profiles"] == [profile]
        w.start("profile", profile)
        w.advance(None)
        card = w.state["snapshot"]["cards"][0]
        assert (card["output"], card["gain"], card["masterOn"]) == (profile["output"], profile["gain"], False)
        assert card["masterCdb"] == [-4750, -4750]
        assert options(w)["activeProfile"] == profile["name"] and options(w)["limitsCdb"] == profile["limits_cdb"]

    with running(binary, fixture) as w:
        assert w.state["snapshot"] == baseline and options(w)["activeProfile"] is None
        assert files(w, "list")["profiles"] == [profile]
        good = library.read_bytes()
        library.write_bytes(b"{")
        assert files(w, "save", profile=profile)["openedProfile"] is None and library.read_bytes() == b"{"
        library.write_bytes(good)

    for phase in PHASES:
        for interrupt in ["cancel", "mute", "external", "kill"]:
            replace(fixture, original)
            with running(binary, fixture) as w:
                previous = options(w)["limitsCdb"]
                w.start("profile", profile)
                w.advance(phase)
                revision = w.state["revision"]
                assert not w.state["snapshot"]["cards"][0]["masterOn"] and options(w)["activeProfile"] is None
                if interrupt == "kill":
                    w.process.kill()
                elif interrupt == "external":
                    report = json.loads(original)
                    mixer = {c["name"]: c for c in report["devices"][0]["controls"]}
                    mixer["DAC Filter Playback Enum"]["value"] = [1]
                    replace(fixture, json.dumps(report).encode())
                    result = w.send("step", revision=revision)
                    assert "external change" in result["message"] and w.state["phase"] is None
                    assert w.state["snapshot"]["cards"][0]["filter"] == "Slow Roll-off"
                    assert options(w)["limitsCdb"] == previous and options(w)["activeProfile"] is None
                else:
                    if interrupt == "mute":
                        w.start("mute", True)
                    else:
                        w.send("cancel", generation=w.state["generation"])
                    stopped = w.state["snapshot"]
                    assert w.state["phase"] is None and not stopped["cards"][0]["masterOn"]
                    assert options(w)["limitsCdb"] == previous and options(w)["activeProfile"] is None
                    assert w.send("step", revision=revision)["snapshot"] == stopped
            if interrupt == "kill":
                with running(binary, fixture) as restarted:
                    assert restarted.state["snapshot"] == baseline and not restarted.state["phase"]
                    assert options(restarted)["activeProfile"] is None
                    assert files(restarted, "list")["profiles"] == [profile]
    print("PASS profile file round trip, schema validation, library persistence, conflict detection, "
          "fixture protection and profile cancellation/mute/external replacement/process death in all five phases")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="xonar-controls-") as directory:
        os.environ["XDG_DATA_HOME"] = str(Path(directory) / "data")
        check(args.binary.resolve(), Path(directory))
        verify_profiles(args.binary.resolve(), Path(directory))
