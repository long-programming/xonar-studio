#!/usr/bin/env python3
"""Compare STX control metadata to alsa-utils, without opening PCM or writing a control."""
import argparse
import json
import os
import re
import subprocess
from decimal import Decimal

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("binary")
parser.add_argument("--card", default="STX")
args = parser.parse_args()


def output(*command):
    return subprocess.check_output(command, env={**os.environ, "LC_ALL": "C"}, text=True)


def require(condition, context):
    if not condition:
        raise SystemExit(f"FAIL: {context}")


report = json.loads(output(args.binary, "controls", "--card", args.card, "--json"))
card = report["card"]
require(card["essence_stx"], "selected card must have the original STX PCI identity")
reference = output("amixer", "-i", "-D", f"hw:{card['index']}", "contents")
controls = {c["numid"]: c for c in report["controls"]}
seen = set()
db_controls = 0
for element in re.split(r"(?=^numid=)", reference, flags=re.M):
    if not element.strip():
        continue
    header, body = element.split("\n", 1)
    numid = int(re.search(r"^numid=(\d+)", header)[1])
    key = f"{card['id']} #{numid}"
    require(numid in controls, f"{key} missing")
    seen.add(numid)
    c = controls[numid]
    info = c["info"]
    require(c["name"] == re.search(r"name='(.*?)'(?:,|$)", header)[1], f"{key} name")
    require(c["interface"].upper() == re.search(r"iface=(\w+)",header)[1], f"{key} interface")
    for field in ("index", "device", "subdevice"):
        match = re.search(rf",{field}=(\d+)",header)
        require(c[field] == (int(match[1]) if match else 0), f"{key} {field}")
    kind, access, count = re.search(r"type=(\w+),access=([^,]+),values=(\d+)",body).groups()
    domain = info["domain"]
    require(domain["type"].upper() == kind and info["count"] == int(count), f"{key} type/count")
    require((info["readable"],info["writable"],info["inactive"]) ==
            (access[0] == "r",access[1] == "w",access[2] == "i"), f"{key} access")
    if kind in ("INTEGER", "INTEGER64"):
        numbers = re.search(r"min=(-?\d+),max=(-?\d+),step=(-?\d+)", body).groups()
        require([domain[k] for k in ("min","max","step")] == list(map(int,numbers)), f"{key} domain")
    if kind == "ENUMERATED":
        require(domain["items"] == re.findall(r"Item #\d+ '(.*)'",body), f"{key} enum labels")
    scale = re.search(r"dBscale-min=(-?[\d.]+)dB,step=([\d.]+)dB,mute=(\d)",body)
    if scale:
        db_controls += 1
        lo,step = (int(Decimal(v) * 100) for v in scale.groups()[:2])
        db = c["db"]
        require([db["min_cdb"],db["step_cdb"],db["mute_at_min"]] == [lo,step,scale[3]=="1"], f"{key} dB scale")
        require(db["max_cdb"] == lo + (domain["max"]-domain["min"]) * step, f"{key} dB maximum")
        require(db["current_cdb"] == [lo + (v-domain["min"]) * step for v in c["value"]], f"{key} channel gain")
    if kind == "IEC958":
        require(len(c["value"]["status"]) == 24, f"{key} IEC958 status length")
    require(not c["errors"], f"{key} {c['errors']}")
require(seen == set(controls), "control inventories differ")
print(f"PASS: {len(seen)} STX controls including inactive elements, {db_controls} dB scales")
