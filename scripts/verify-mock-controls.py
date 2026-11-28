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
    for phase in PHASES:
        replace(fixture, original)
        with running(binary, fixture) as w:
            baseline = w.state["snapshot"]
            w.start("output", "Headphones")
            w.advance(phase)
            assert not w.state["snapshot"]["cards"][0]["masterOn"]
            w.process.kill()
        assert fixture.read_bytes() == original
        with running(binary, fixture) as w:
            assert w.state["phase"] is None and w.state["snapshot"] == baseline
            w.start("output", "Headphones")
            w.advance(phase)
            revision, generation = w.state["revision"], w.state["generation"]
            # An equivalent rewrite leaves the in-memory transaction intact.
            replace(fixture, json.dumps(json.loads(original), separators=(",", ":")).encode())
            assert w.send("refresh")["revision"] == revision
            changed = json.loads(original)
            dev = changed["devices"][0]
            settings = {c["name"]: c for c in dev["controls"]}
            settings["Analog Output"]["value"] = [2]
            settings["Headphones Impedance Playback Enum"]["value"] = [3]
            settings["Master Playback Switch"]["value"] = [False]
            settings["Master Playback Volume"]["value"] = [152, 137]
            settings["Master Playback Volume"]["db"]["current_cdb"] = [-5150, -5900]
            graph = changed["routing"]["devices"][0]["parameters"]
            graph["Route"] = [graph["EnumRoute"][2]]
            replace(fixture, json.dumps(changed).encode())
            result = w.send("step", revision=revision)
            external = result["snapshot"]
            card = external["cards"][0]
            assert result["phase"] is None and "external change" in result["message"]
            assert card["output"] == "FP Headphones" and card["gain"] == "300-600 ohms"
            assert card["masterCdb"] == [-5150, -5900] and not card["masterOn"]
            w.send("request", revision=revision, generation=generation, slot=card["slot"], id=card["id"],
                   action={"kind": "mute", "value": False})
            assert w.state["snapshot"] == external and w.state["phase"] is None
            assert "state changed" in w.state["message"]
            assert w.send("step", revision=revision)["snapshot"] == external
    print("PASS worker kill and restart, equivalent fixture rewrite, external replacement and stale requests in all five phases")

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
    print("PASS disappearance, malformed source and replacement card at the same slot discard pending work")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory(prefix="xonar-controls-") as directory:
        check(args.binary.resolve(), Path(directory))
