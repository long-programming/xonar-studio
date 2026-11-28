//! Editable mixer settings for the original STX. Driver references are documented
//! in docs/hardware-settings.md. Missing or unfamiliar controls stay unavailable.
use crate::{Backend, Card, Control, Domain, Linux, alsa, stx_settings::FILTERS};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, fs, os::unix::fs::MetadataExt};

const CAPTURE_SWITCHES: [&str; 3] = [
    "Mic Capture Switch",
    "Line Capture Switch",
    "Aux Capture Switch",
];

enum Kind {
    Switch,
    Enumeration(&'static [&'static str]),
    CaptureLevel(u32),
}

struct Spec {
    name: &'static str,
    label: &'static str,
    kind: Kind,
    default: Option<u32>,
}

use Kind::{CaptureLevel, Enumeration, Switch};
const fn spec(name: &'static str, label: &'static str, kind: Kind, default: Option<u32>) -> Spec {
    Spec {
        name,
        label,
        kind,
        default,
    }
}

const SETTINGS: &[Spec] = &[
    spec(
        "DAC Filter Playback Enum",
        "DAC filter",
        Enumeration(&FILTERS),
        Some(0),
    ),
    spec(
        "De-emphasis Playback Switch",
        "DAC de-emphasis",
        Switch,
        Some(0),
    ),
    spec(
        "Mic Source Capture Enum",
        "Microphone jack",
        Enumeration(&["Mic Jack", "Front Panel"]),
        None,
    ),
    spec("Mic Capture Switch", "Microphone capture", Switch, Some(0)),
    spec(
        "Mic Capture Volume",
        "Microphone capture level",
        CaptureLevel(1),
        Some(23),
    ),
    spec(
        "Mic Boost (+20dB)",
        "Microphone boost (+20 dB)",
        Switch,
        Some(0),
    ),
    spec("Line Capture Switch", "Line capture", Switch, Some(1)),
    spec("Aux Capture Switch", "Aux capture", Switch, Some(0)),
    spec(
        "Aux Capture Volume",
        "Aux capture level",
        CaptureLevel(2),
        Some(23),
    ),
    spec(
        "IEC958 Validity Check Capture Switch",
        "S/PDIF capture validity check",
        Switch,
        None,
    ),
];

#[derive(Serialize)]
pub struct Entry {
    name: &'static str,
    label: &'static str,
    choices: Vec<String>,
    values: Vec<u32>,
    default: Option<u32>,
}

impl Spec {
    fn entry(&self, control: &Control) -> Option<Entry> {
        let info = control.info.as_ref()?;
        if control.name != self.name
            || !control.interface.eq_ignore_ascii_case("MIXER")
            || (control.device, control.subdevice, control.index) != (0, 0, 0)
            || !control.errors.is_empty()
            || !info.readable
            || !info.writable
            || info.inactive
            || info.volatile
        {
            return None;
        }
        let raw = control.value.as_ref()?.as_array()?;
        if raw.len() != info.count as usize {
            return None;
        }
        let mut values = Vec::new();
        let choices = match (&self.kind, &info.domain) {
            (Switch, Domain::Boolean) if info.count == 1 => {
                values.push(raw[0].as_bool()? as u32);
                vec!["Off".into(), "On".into()]
            }
            (Enumeration(labels), Domain::Enumerated { items })
                if info.count == 1 && items == labels =>
            {
                values.push(u32::try_from(raw[0].as_u64()?).ok()?);
                items.clone()
            }
            (
                CaptureLevel(count),
                Domain::Integer {
                    min: 0,
                    max: 31,
                    step: 0 | 1,
                },
            ) if info.count == *count => {
                values = raw
                    .iter()
                    .map(|v| u32::try_from(v.as_u64()?).ok())
                    .collect::<Option<_>>()?;
                let db = control.db.as_ref()?;
                if (db.min_cdb, db.max_cdb, db.step_cdb, db.mute_at_min)
                    != (-3450, 1200, Some(150), Some(false))
                    || db.current_cdb
                        != values
                            .iter()
                            .map(|&v| -3450 + i64::from(v) * 150)
                            .collect::<Vec<_>>()
                {
                    return None;
                }
                (0..32)
                    .map(|v| format!("{} dB", -34.5 + f64::from(v) * 1.5))
                    .collect()
            }
            _ => return None,
        };
        values
            .iter()
            .all(|&v| (v as usize) < choices.len())
            .then_some(Entry {
                name: self.name,
                label: self.label,
                choices,
                values,
                default: self.default,
            })
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Target {
    pub slot: String,
    pub id: String,
    instance: String,
}

fn resolve(slot: &str, id: &str) -> Result<(Card, Target)> {
    let card = Linux
        .cards()?
        .into_iter()
        .find(|c| {
            c.essence_stx
                && c.driver.as_deref() == Some("snd_virtuoso")
                && c.pci_slot.as_deref() == Some(slot)
                && c.id == id
        })
        .context("Selected Essence STX is unavailable")?;
    let target = card_target(&card)?;
    Ok((card, target))
}

fn card_target(card: &Card) -> Result<Target> {
    let object = fs::metadata(format!("/sys/class/sound/card{}", card.index))?;
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    Ok(Target {
        slot: card.pci_slot.clone().context("Missing PCI slot")?,
        id: card.id.clone(),
        instance: format!("{}-{}-{}", boot.trim(), object.dev(), object.ino()),
    })
}

#[derive(Serialize)]
pub struct Editor {
    pub target: Target,
    pub settings: Vec<Entry>,
}

pub fn inspect(slot: &str, id: &str) -> Result<Editor> {
    let (card, target) = resolve(slot, id)?;
    let controls = Linux.controls(&card)?;
    let mut settings: Vec<_> = SETTINGS
        .iter()
        .filter_map(|s| controls.iter().find_map(|c| s.entry(c)))
        .collect();
    // The STX driver may disable other capture inputs from inside a switch put.
    // Offer those switches only if we can validate and lock their whole group.
    if !CAPTURE_SWITCHES
        .iter()
        .all(|name| settings.iter().any(|s| s.name == *name))
    {
        settings.retain(|s| !CAPTURE_SWITCHES.contains(&s.name));
    }
    ensure!(
        resolve(slot, id)?.1 == target,
        "Card changed during discovery"
    );
    Ok(Editor { target, settings })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Edit {
    pub target: Target,
    pub name: String,
    pub expected: BTreeMap<String, Vec<u32>>,
    pub values: Vec<u32>,
}

pub fn apply(edit: Edit) -> Result<()> {
    let spec = SETTINGS
        .iter()
        .find(|s| s.name == edit.name)
        .context("Unsupported setting")?;
    let (card, target) = resolve(&edit.target.slot, &edit.target.id)?;
    ensure!(
        target == edit.target,
        "Card changed. Reopen hardware settings."
    );
    let handle = open_target(&card, &target)?;
    let names = if CAPTURE_SWITCHES.contains(&spec.name) {
        &CAPTURE_SWITCHES[..]
    } else {
        std::slice::from_ref(&spec.name)
    };

    for name in names {
        handle.lock(name)?;
    }
    for name in names {
        let sibling = SETTINGS.iter().find(|s| s.name == *name).unwrap();
        let current = sibling
            .entry(&handle.inspect(name)?)
            .context("Control unavailable or its format changed")?;
        ensure!(
            edit.expected.get(*name) == Some(&current.values),
            "Mixer changed. Review the current settings."
        );
        if current.name == spec.name {
            ensure!(
                edit.values.len() == current.values.len()
                    && edit
                        .values
                        .iter()
                        .all(|&v| (v as usize) < current.choices.len()),
                "Invalid setting value"
            );
        }
    }
    if edit.expected[spec.name] != edit.values {
        handle.write(spec.name, &edit.values)?;
        let result = handle
            .inspect(spec.name)
            .context("Write submitted. Could not read back the setting")?;
        ensure!(
            spec.entry(&result).is_some_and(|e| e.values == edit.values),
            "Write submitted. Driver readback differs from the request."
        );
    }
    Ok(())
}

fn open_target(card: &Card, target: &Target) -> Result<alsa::Editor> {
    let handle = alsa::open_editor(card)?;
    ensure!(
        resolve(&target.slot, &target.id)?.1 == *target,
        "Card changed during open"
    );
    Ok(handle)
}

const OUTPUT: Spec = spec(
    "Analog Output",
    "Analog output",
    Enumeration(&crate::stx_settings::OUTPUTS),
    None,
);
const GAIN: Spec = spec(
    "Headphones Impedance Playback Enum",
    "Headphone gain",
    Enumeration(&crate::stx_settings::BANDS),
    Some(0),
);

fn desktop_device<'a>(card: &Card, graph: &'a crate::Routing) -> Option<&'a serde_json::Value> {
    let path = format!("pci-{}", card.pci_slot.as_ref()?);
    let mut devices = graph
        .devices
        .iter()
        .filter(|d| d["properties"]["device.bus-path"] == path);
    let device = devices.next()?;
    if devices.next().is_some() {
        return None;
    }
    Some(device)
}

fn desktop_output(device: &serde_json::Value) -> Option<u32> {
    let mut routes = device["parameters"]["Route"]
        .as_array()?
        .iter()
        .filter(|r| r["direction"] == "Output");
    let route = routes.next()?;
    if routes.next().is_some() {
        return None;
    }
    crate::stx_settings::ACP_ROUTES
        .iter()
        .position(|&r| route["name"] == r)
        .map(|i| i as u32)
}

fn playback_closed(card: &Card) -> bool {
    let mut streams = card
        .pcm_hw_params
        .iter()
        .filter(|(path, _)| path.split('/').next().is_some_and(|p| p.ends_with('p')))
        .peekable();
    streams.peek().is_some() && streams.all(|(_, state)| state == "closed")
}

pub fn gain_observation(
    card: &Card,
    controls: &[Control],
    graph: &crate::Routing,
) -> Option<serde_json::Value> {
    if !card.essence_stx || card.driver.as_deref() != Some("snd_virtuoso") {
        return None;
    }
    let target = card_target(card).ok()?;
    let selection = |s: &Spec| {
        controls
            .iter()
            .find_map(|c| s.entry(c))
            .map(|e| e.values[0])
    };
    Some(serde_json::json!({
        "target":target, "output":selection(&OUTPUT)?, "desktop":desktop_output(desktop_device(card, graph)?).map(i64::from).unwrap_or(-1),
        "band":selection(&GAIN)?, "bands":crate::stx_settings::BANDS, "idle":playback_closed(card)
    }))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GainEdit {
    target: Target,
    jack: u32,
    expected: u32,
    band: u32,
}

pub enum GainOutcome {
    Verified,
    WaitingForIdle,
}

// KDE owns output selection and volume. Only the shared headphone gain is written.
// Lock the output alongside it so a concurrent mixer client cannot move the write
// to the other jack between the final route comparison and driver readback.
pub fn apply_gain(edit: GainEdit) -> Result<GainOutcome> {
    ensure!(
        (1..=2).contains(&edit.jack) && edit.band < 4 && edit.expected < 4,
        "Invalid headphone gain request"
    );
    let (card, target) = resolve(&edit.target.slot, &edit.target.id)?;
    ensure!(target == edit.target, "Card changed");
    ensure!(
        desktop_device(&card, &Linux.routing()?).and_then(desktop_output) == Some(edit.jack),
        "KDE output changed"
    );
    let handle = open_target(&card, &target)?;
    handle.lock(OUTPUT.name)?;
    handle.lock(GAIN.name)?;
    let current = |s: &Spec| -> Result<u32> {
        Ok(s.entry(&handle.inspect(s.name)?)
            .context("Headphone control unavailable or changed")?
            .values[0])
    };
    ensure!(current(&OUTPUT)? == edit.jack, "Headphone jack changed");
    ensure!(
        current(&GAIN)? == edit.expected,
        "Headphone gain changed externally"
    );
    if edit.band != edit.expected {
        let (latest, identity) = resolve(&target.slot, &target.id)?;
        ensure!(identity == target, "Card changed");
        if edit.band > edit.expected && !playback_closed(&latest) {
            return Ok(GainOutcome::WaitingForIdle);
        }
        handle.write(GAIN.name, &[edit.band])?;
        ensure!(
            current(&GAIN)? == edit.band,
            "Gain submitted; driver readback differs"
        );
    }
    Ok(GainOutcome::Verified)
}
