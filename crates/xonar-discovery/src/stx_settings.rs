//! Control metadata shared by the status reader and the in-memory STX simulator.
use crate::{Control, Domain, ElementInfo};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;

pub const OUTPUTS: [&str; 3] = ["Speakers", "Headphones", "FP Headphones"];
pub const BANDS: [&str; 4] = ["< 32 ohms", "32-64 ohms", "64-300 ohms", "300-600 ohms"];
// Names and numbering in the archived original-STX ACP graph.
pub const ACP_ROUTES: [&str; 3] = [
    "analog-output;output-speaker",
    "analog-output;output-headphones-1",
    "analog-output;output-headphones-2",
];

pub const FILTERS: [&str; 2] = ["Sharp Roll-off", "Slow Roll-off"];

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Ord, PartialOrd)]
#[serde(rename_all = "camelCase")]
pub enum Setting {
    Filter,
    Deemphasis,
    AnalogMonitor,
    AnalogMonitorLevel,
    DigitalMonitor,
    DigitalMonitorLevel,
}

pub(crate) fn element<'a>(
    controls: &'a [Control],
    name: &str,
) -> Result<(usize, &'a ElementInfo, &'a Value)> {
    let mut matches = controls.iter().enumerate().filter(|(_, c)| {
        c.name == name
            && c.interface.eq_ignore_ascii_case("MIXER")
            && (c.index, c.device, c.subdevice) == (0, 0, 0)
    });
    let (index, control) = matches.next().with_context(|| format!("Missing {name}"))?;
    ensure!(matches.next().is_none(), "Ambiguous {name}");
    let info = control.info.as_ref().context("Missing control metadata")?;
    ensure!(
        info.readable && !info.inactive && control.errors.is_empty(),
        "{name} is unavailable"
    );
    Ok((
        index,
        info,
        control.value.as_ref().context("Missing control value")?,
    ))
}

impl Setting {
    pub(crate) const ALL: [Self; 6] = [
        Self::Filter,
        Self::Deemphasis,
        Self::AnalogMonitor,
        Self::AnalogMonitorLevel,
        Self::DigitalMonitor,
        Self::DigitalMonitorLevel,
    ];
    fn name(self) -> &'static str {
        match self {
            Self::Filter => "DAC Filter Playback Enum",
            Self::Deemphasis => "De-emphasis Playback Switch",
            Self::AnalogMonitor => "Analog Input Monitor Playback Switch",
            Self::DigitalMonitor => "Digital Input Monitor Playback Switch",
            Self::AnalogMonitorLevel => "Analog Input Monitor Playback Volume",
            Self::DigitalMonitorLevel => "Digital Input Monitor Playback Volume",
        }
    }
    pub(crate) fn target(self, value: &Value) -> Result<i64> {
        match self {
            Self::Filter => FILTERS
                .iter()
                .position(|label| value.as_str() == Some(*label))
                .map(|i| i as i64)
                .context("Unknown DAC filter"),
            Self::AnalogMonitorLevel | Self::DigitalMonitorLevel => value
                .as_i64()
                .filter(|n| matches!(n, -600 | 0))
                .context("Monitor level must be −6 dB or 0 dB"),
            _ => value
                .as_bool()
                .map(i64::from)
                .context("Switch requires an on/off value"),
        }
    }

    pub(crate) fn read(self, controls: &[Control], require_writable: bool) -> Result<(usize, i64)> {
        let (index, info, values) = element(controls, self.name())?;
        ensure!(
            info.count == 1 && (!require_writable || info.writable),
            "Unavailable {}",
            self.name()
        );
        let values = values
            .as_array()
            .filter(|a| a.len() == 1)
            .context("Expected one control value")?;
        let raw = &values[0];
        let value = match self {
            Self::Filter => {
                ensure!(
                    matches!(&info.domain, Domain::Enumerated{items} if items == &FILTERS),
                    "Unexpected filter choices"
                );
                raw.as_i64()
                    .filter(|v| (0..FILTERS.len() as i64).contains(v))
                    .context("Invalid filter readback")?
            }
            Self::AnalogMonitorLevel | Self::DigitalMonitorLevel => {
                ensure!(
                    matches!(
                        info.domain,
                        Domain::Integer {
                            min: 0,
                            max: 1,
                            step: 0 | 1
                        }
                    ),
                    "Unexpected monitor range"
                );
                let raw = raw
                    .as_i64()
                    .filter(|v| matches!(v, 0 | 1))
                    .context("Invalid monitor volume")?;
                let cdb = (raw - 1) * 600;
                let db = controls[index]
                    .db
                    .as_ref()
                    .context("Missing monitor dB scale")?;
                ensure!(
                    (db.min_cdb, db.max_cdb, db.step_cdb, db.mute_at_min)
                        == (-600, 0, Some(600), Some(false))
                        && db.current_cdb == [cdb],
                    "Inconsistent monitor level readback"
                );
                cdb
            }
            _ => {
                ensure!(
                    matches!(info.domain, Domain::Boolean),
                    "Unexpected switch domain"
                );
                i64::from(raw.as_bool().context("Invalid switch readback")?)
            }
        };
        Ok((index, value))
    }

    pub(crate) fn apply_to_mock(self, controls: &mut [Control], target: i64) -> Result<()> {
        let (index, _) = self.read(controls, true)?;
        let control = &mut controls[index];
        control.value = Some(match self {
            Self::Filter => json!([target]),
            Self::AnalogMonitorLevel | Self::DigitalMonitorLevel => {
                control
                    .db
                    .as_mut()
                    .context("Missing monitor dB scale")?
                    .current_cdb = vec![target];
                json!([1 + target / 600])
            }
            _ => json!([target != 0]),
        });
        Ok(())
    }

    pub(crate) fn explicit_unmute(
        self,
        old: i64,
        target: i64,
        observed: &BTreeMap<Self, i64>,
    ) -> Result<bool> {
        match self {
            Self::AnalogMonitor | Self::DigitalMonitor if target == 1 => {
                let level = if self == Self::AnalogMonitor {
                    Self::AnalogMonitorLevel
                } else {
                    Self::DigitalMonitorLevel
                };
                ensure!(observed.contains_key(&level), "Monitor level unavailable");
                Ok(true)
            }
            Self::AnalogMonitorLevel | Self::DigitalMonitorLevel if target > old => {
                let switch = if self == Self::AnalogMonitorLevel {
                    Self::AnalogMonitor
                } else {
                    Self::DigitalMonitor
                };
                Ok(*observed
                    .get(&switch)
                    .context("Monitor switch unavailable")?
                    == 1)
            }
            _ => Ok(false),
        }
    }
}

pub(crate) fn observed_settings(controls: &[Control]) -> BTreeMap<Setting, i64> {
    Setting::ALL
        .into_iter()
        .filter_map(|s| Some((s, s.read(controls, false).ok()?.1)))
        .collect()
}

pub fn input_monitors(controls: &[Control]) -> Value {
    let monitor = |switch: Setting, level: Setting| {
        json!({"enabled":switch.read(controls,false).ok().map(|(_,v)| v != 0),
               "levelCdb":level.read(controls,false).ok().map(|(_,v)| v)})
    };
    json!({"analog":monitor(Setting::AnalogMonitor,Setting::AnalogMonitorLevel),
           "digital":monitor(Setting::DigitalMonitor,Setting::DigitalMonitorLevel)})
}
