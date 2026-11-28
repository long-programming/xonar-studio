#!/usr/bin/python3
"""Exercise process interruption, fixture replacement and stale commands on the mock worker."""
import argparse
import json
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


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="xonar-controls-") as directory:
        check(args.binary.resolve(), Path(directory))
