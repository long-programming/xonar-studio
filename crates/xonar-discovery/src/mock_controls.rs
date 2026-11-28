//! Guarded writes to a private, in-memory mock report. Linux has no write implementation.
use crate::stx_settings::{FILTERS, Setting, element, observed_settings};
use crate::{Control, Domain, ElementInfo, Inventory, Mock};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const OUTPUTS: [&str; 3] = ["Speakers", "Headphones", "FP Headphones"];
pub const BANDS: [&str; 4] = ["< 32 ohms", "32-64 ohms", "64-300 ohms", "300-600 ohms"];
const ROUTES: [&str; 3] = ["speaker", "rear-headphones", "front-headphones"];
// Names and numbering in the archived original-STX ACP graph.
const ACP_ROUTES: [&str; 3] = [
    "analog-output;output-speaker",
    "analog-output;output-headphones-1",
    "analog-output;output-headphones-2",
];
fn route_matches(route: &Value, output: usize) -> bool {
    route["name"] == ROUTES[output] || route["name"] == ACP_ROUTES[output]
}
const FLOOR: i64 = 135; // -60 dB on the verified 0.5 dB mock DAC scale
const RAMP_STEP: i64 = 12;

#[derive(Debug, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "lowercase")]
pub enum Request {
    Output(String),
    Gain(String),
    Mute(bool),
    Setting { control: Setting, value: Value },
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct State {
    output: usize,
    gain: usize,
    on: bool,
    levels: [i64; 2],
}

struct Elements {
    output: usize,
    gain: usize,
    master: usize,
    volume: usize,
}

fn control<'a>(controls: &'a [Control], name: &str) -> Result<(usize, &'a ElementInfo, &'a Value)> {
    let (index, info, value) = element(controls, name)?;
    ensure!(info.writable, "{name} is read-only");
    Ok((index, info, value))
}

fn selection(controls: &[Control], name: &str, labels: &[&str]) -> Result<(usize, usize)> {
    let (index, info, value) = control(controls, name)?;
    ensure!(
        matches!(&info.domain, Domain::Enumerated { items } if items == labels) && info.count == 1,
        "Unexpected {name} domain"
    );
    let [n]: [usize; 1] = serde_json::from_value(value.clone())?;
    ensure!(n < labels.len(), "Invalid {name} value");
    Ok((index, n))
}

fn read(inv: &Inventory) -> Result<(Elements, State)> {
    let controls = &inv.controls;
    let (output, route) = selection(controls, "Analog Output", &OUTPUTS)?;
    let (gain, band) = selection(controls, "Headphones Impedance Playback Enum", &BANDS)?;
    let (master, info, value) = control(controls, "Master Playback Switch")?;
    ensure!(
        matches!(info.domain, Domain::Boolean) && info.count == 1,
        "Unexpected master switch"
    );
    let [on]: [bool; 1] = serde_json::from_value(value.clone())?;
    let (volume, info, value) = control(controls, "Master Playback Volume")?;
    ensure!(
        matches!(
            info.domain,
            Domain::Integer {
                min: FLOOR,
                max: 255,
                step: 0 | 1
            }
        ) && info.count == 2,
        "Unexpected master volume range"
    );
    let levels: [i64; 2] = serde_json::from_value(value.clone())?;
    let scale = controls[volume].db.as_ref().context("Missing DAC scale")?;
    ensure!(
        levels.iter().all(|v| (FLOOR..=255).contains(v))
            && (
                scale.min_cdb,
                scale.max_cdb,
                scale.step_cdb,
                scale.mute_at_min
            ) == (-6000, 0, Some(50), Some(false))
            && scale.current_cdb == levels.map(cdb),
        "Inconsistent DAC readback"
    );
    Ok((
        Elements {
            output,
            gain,
            master,
            volume,
        },
        State {
            output: route,
            gain: band,
            on,
            levels,
        },
    ))
}

fn cdb(value: i64) -> i64 {
    (value - 255) * 50
}

fn ceiling(output: usize, gain: usize) -> i64 {
    if output == 0 {
        215
    } else {
        [195, 185, 175, 165][gain]
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Phase {
    Attenuate,
    Apply,
    Verify,
    Restore,
    Release,
}

struct GraphRoute {
    device: usize,
    position: usize,
    observed: Value,
    target: Value,
}

struct Transaction {
    card: usize,
    expected: State,
    destination: State,
    graph: GraphRoute,
    settings: BTreeMap<Setting, i64>,
    change: Option<(Setting, i64)>,
    phase: Phase,
}

pub struct GuardedMock {
    backend: Mock,
    pending: Option<Transaction>,
}

impl GuardedMock {
    pub fn new(backend: Mock) -> Self {
        Self {
            backend,
            pending: None,
        }
    }
    pub fn backend(&self) -> &Mock {
        &self.backend
    }
    pub fn phase(&self) -> Option<&'static str> {
        self.pending.as_ref().map(|t| match t.phase {
            Phase::Attenuate => "Attenuating",
            Phase::Apply => "Switching",
            Phase::Verify => "Checking readback",
            Phase::Restore => "Restoring bounded level",
            Phase::Release => "Checking final level",
        })
    }
    fn card(&self, slot: &str, id: &str) -> Result<usize> {
        ensure!(!slot.is_empty() && !id.is_empty(), "Missing card identity");
        let mut matches = self
            .backend
            .0
            .devices
            .iter()
            .enumerate()
            .filter(|(_, inv)| inv.card.pci_slot.as_deref() == Some(slot));
        let (i, inv) = matches.next().context("Mock card removed")?;
        let c = &inv.card;
        ensure!(
            matches.next().is_none()
                && self
                    .backend
                    .0
                    .devices
                    .iter()
                    .filter(|d| d.card.id == id || d.card.index == c.index)
                    .count()
                    == 1
                && c.id == id
                && c.essence_stx
                && c.pci_id
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case("13f6:8788"))
                && c.subsystem_id
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case("1043:835c")),
            "Mock card identity mismatch"
        );
        Ok(i)
    }
    fn route(&self, slot: &str, source: usize, target: usize) -> Result<GraphRoute> {
        let graph = self
            .backend
            .0
            .routing
            .as_ref()
            .context("Missing mock graph")?;
        let path = format!("pci-{slot}");
        let mut devices = graph
            .devices
            .iter()
            .enumerate()
            .filter(|(_, d)| d["properties"]["device.bus-path"] == path);
        let (index, device) = devices.next().context("Mock graph device unavailable")?;
        ensure!(devices.next().is_none(), "Ambiguous mock graph device");
        let params = &device["parameters"];
        let is_output = |v: &Value| v["direction"].is_null() || v["direction"] == "Output";
        let mut routes = params["EnumRoute"]
            .as_array()
            .context("Missing mock routes")?
            .iter()
            .filter(|r| is_output(r) && route_matches(r, target) && r["available"] != "no");
        let route = routes
            .next()
            .context("Destination mock route unavailable")?;
        ensure!(routes.next().is_none(), "Ambiguous mock route");
        let mut active = params["Route"]
            .as_array()
            .context("No active mock routes")?
            .iter()
            .enumerate()
            .filter(|(_, r)| is_output(r));
        let (position, observed) = active.next().context("No active mock output")?;
        ensure!(active.next().is_none(), "Ambiguous active mock output");
        ensure!(
            route_matches(observed, source),
            "Hardware output and mock graph route disagree"
        );
        if let Some(profiles) = route["profiles"].as_array() {
            ensure!(
                params["Profile"]
                    .as_array()
                    .is_some_and(|active| active.iter().any(|p| profiles.contains(&p["index"]))),
                "Destination outside the active mock profile"
            );
        }
        if let Some(devices) = route["devices"].as_array() {
            ensure!(
                devices.contains(&observed["device"]),
                "Destination unavailable on the active mock device"
            );
        }
        let mut target = route.clone();
        for key in ["device", "profile", "props", "save"] {
            if let Some(value) = observed.get(key) {
                target[key] = value.clone();
            }
        }
        Ok(GraphRoute {
            device: index,
            position,
            observed: observed.clone(),
            target,
        })
    }
    pub fn choices(&self, slot: &str, id: &str) -> Result<Value> {
        let index = self.card(slot, id)?;
        let (_, state) = read(&self.backend.0.devices[index])?;
        let outputs: Vec<_> = OUTPUTS
            .into_iter()
            .enumerate()
            .filter(|(i, _)| self.route(slot, state.output, *i).is_ok())
            .map(|(_, v)| v)
            .collect();
        let can_unmute = outputs.contains(&OUTPUTS[state.output]);
        let controls = &self.backend.0.devices[index].controls;
        let writable = |setting: Setting| can_unmute && setting.read(controls, true).is_ok();
        let monitor = |switch: Setting, level: Setting| {
            json!({
                "toggle":writable(switch), "level":writable(level)
            })
        };
        Ok(json!({"outputs":outputs,"canUnmute":can_unmute,
            "bands":if state.output == 0 || !can_unmute { &[][..] } else { &BANDS[..] },
            "filters":if writable(Setting::Filter) { &FILTERS[..] } else { &[][..] },
            "deemphasis":writable(Setting::Deemphasis),
            "monitors":{"analog":monitor(Setting::AnalogMonitor,Setting::AnalogMonitorLevel),
                        "digital":monitor(Setting::DigitalMonitor,Setting::DigitalMonitorLevel)}}))
    }

    pub fn cancel(&mut self) -> &'static str {
        if self.pending.take().is_some() {
            "Transition cancelled. Master remains muted."
        } else {
            "No transition in progress."
        }
    }

    pub fn request(&mut self, slot: &str, id: &str, request: Request) -> Result<&'static str> {
        let index = self.card(slot, id)?;
        let (elements, state) = read(&self.backend.0.devices[index])?;
        if matches!(request, Request::Mute(true)) {
            ensure!(
                self.pending.as_ref().is_none_or(|t| t.card == index),
                "Another card is switching"
            );
            self.pending = None;
            self.backend.0.devices[index].controls[elements.master].value = Some(json!([false]));
            return Ok("Master muted.");
        }
        ensure!(
            self.pending.is_none(),
            "A transition is already in progress"
        );
        let controls = &self.backend.0.devices[index].controls;
        let settings = observed_settings(controls);
        let mut change = None;
        let mut dest = state;

        let phase = match request {
            Request::Output(label) => {
                dest.output = OUTPUTS
                    .iter()
                    .position(|v| *v == label)
                    .context("Unknown analog output")?;
                if dest.output == state.output {
                    self.route(slot, state.output, dest.output)?;
                    return Ok("Output already selected.");
                }
                if state.output == 0 && dest.output != 0 && dest.gain > 0 {
                    dest.on = false;
                }
                Phase::Attenuate
            }
            Request::Gain(label) => {
                ensure!(state.output != 0, "Choose a headphone output first");
                dest.gain = BANDS
                    .iter()
                    .position(|v| *v == label)
                    .context("Unknown headphone gain band")?;
                if dest.gain == state.gain {
                    return Ok("Gain already selected.");
                }
                if dest.gain > state.gain {
                    dest.on = false;
                }
                Phase::Attenuate
            }
            Request::Setting { control, value } => {
                let (_, old) = control.read(controls, true)?;
                let target = control.target(&value)?;
                if old == target {
                    return Ok("Setting already selected.");
                }
                if control.explicit_unmute(old, target, &settings)? {
                    dest.on = false;
                }
                change = Some((control, target));
                Phase::Attenuate
            }
            Request::Mute(false) => {
                if state.on {
                    return Ok("Master already unmuted.");
                }
                dest.on = true;
                Phase::Restore
            }
            Request::Mute(true) => unreachable!(),
        };
        let graph = self.route(slot, state.output, dest.output)?;
        dest.levels = state.levels.map(|v| v.min(ceiling(dest.output, dest.gain)));
        self.backend.0.devices[index].controls[elements.master].value = Some(json!([false]));
        self.pending = Some(Transaction {
            card: index,
            expected: State { on: false, ..state },
            destination: dest,
            graph,
            settings,
            change,
            phase,
        });
        Ok("Transition in progress.")
    }

    pub fn step(&mut self) -> Result<&'static str> {
        // Taking ownership discards all pending work on any failed readback.
        let Some(mut t) = self.pending.take() else {
            return Ok("No transition in progress.");
        };
        let inv = &mut self.backend.0.devices[t.card];
        let (e, actual) = read(inv)?;
        ensure!(
            actual == t.expected && !actual.on && observed_settings(&inv.controls) == t.settings,
            "Control readback changed. Transition stopped."
        );
        let route = self
            .backend
            .0
            .routing
            .as_mut()
            .and_then(|g| g.devices.get_mut(t.graph.device))
            .and_then(|d| d["parameters"]["Route"].as_array_mut())
            .and_then(|r| r.get_mut(t.graph.position))
            .context("Mock graph route disappeared")?;
        ensure!(
            *route == t.graph.observed,
            "Mock graph readback changed. Transition stopped."
        );
        let dest = t.destination;
        match t.phase {
            Phase::Attenuate | Phase::Restore => {
                let target = if t.phase == Phase::Attenuate {
                    [FLOOR; 2]
                } else {
                    dest.levels
                };
                let levels = std::array::from_fn(|i| {
                    let from = actual.levels[i];
                    from + (target[i] - from).clamp(-RAMP_STEP, RAMP_STEP)
                });
                inv.controls[e.volume].value = Some(json!(levels));
                inv.controls[e.volume].db.as_mut().unwrap().current_cdb = levels.map(cdb).to_vec();
                t.expected.levels = levels;
                if levels == target {
                    t.phase = if t.phase == Phase::Attenuate {
                        Phase::Apply
                    } else {
                        Phase::Release
                    };
                }
            }
            Phase::Apply => {
                ensure!(
                    actual.levels == [FLOOR; 2],
                    "Switch requires full attenuation"
                );
                if let Some((setting, target)) = t.change {
                    setting.apply_to_mock(&mut inv.controls, target)?;
                    t.settings.insert(setting, target);
                } else if actual.output != dest.output {
                    *route = t.graph.target.clone();
                    t.graph.observed = route.clone();
                    inv.controls[e.output].value = Some(json!([dest.output]));
                } else {
                    inv.controls[e.gain].value = Some(json!([dest.gain]));
                }
                t.expected.output = dest.output;
                t.expected.gain = dest.gain;
                t.phase = Phase::Verify;
            }
            Phase::Verify | Phase::Release => {
                if t.phase == Phase::Verify {
                    t.phase = Phase::Restore;
                } else {
                    ensure!(
                        actual.levels == dest.levels
                            && actual.output == dest.output
                            && actual.gain == dest.gain,
                        "Destination readback mismatch"
                    );
                    inv.controls[e.master].value = Some(json!([dest.on]));
                    return Ok(if dest.on {
                        "Applied."
                    } else {
                        "Applied. Master remains muted."
                    });
                }
            }
        }
        self.pending = Some(t);
        Ok("Transition in progress.")
    }
}

#[cfg(test)]
mod tests;
