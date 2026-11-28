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
    let object = fs::metadata(format!("/sys/class/sound/card{}", card.index))?;
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    let target = Target {
        slot: slot.into(),
        id: id.into(),
        instance: format!("{}-{}-{}", boot.trim(), object.dev(), object.ino()),
    };
    Ok((card, target))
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
    let handle = alsa::open_editor(&card)?;
    // Revalidate after opening. From here each lock, comparison and write uses
    // this same descriptor, which cannot be retargeted by a recycled card index.
    ensure!(
        resolve(&target.slot, &target.id)?.1 == target,
        "Card changed during open"
    );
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
