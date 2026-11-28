//! Portable, original-STX mock profiles. Level limits are DAC attenuation in hundredths of a dB.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Limits {
    pub speakers: i64,
    pub rear_headphones: i64,
    pub front_headphones: i64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            speakers: -2000,
            rear_headphones: -3000,
            front_headphones: -3000,
        }
    }
}

impl Limits {
    pub fn validate(self) -> Result<()> {
        for value in [self.speakers, self.rear_headphones, self.front_headphones] {
            ensure!(
                (-6000..=0).contains(&value) && value % 50 == 0,
                "Route limits must be −60 to 0 dB in 0.5 dB steps"
            );
        }
        Ok(())
    }

    pub(crate) fn for_output(self, output: usize) -> i64 {
        [self.speakers, self.rear_headphones, self.front_headphones][output]
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Profile {
    pub schema_version: u32,
    pub device: String,
    pub name: String,
    pub output: String,
    pub gain: String,
    pub limits_cdb: Limits,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub impedance_ohms: Option<u16>,
}

impl Profile {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.schema_version == 1,
            "Unsupported headphone profile version {}",
            self.schema_version
        );
        ensure!(
            self.device == "xonar-essence-stx",
            "Profile targets a different device"
        );
        ensure!(
            !self.name.is_empty()
                && self.name.len() <= 80
                && self.name.trim() == self.name
                && !self.name.chars().any(char::is_control),
            "Enter a profile name of 1–80 UTF-8 bytes without surrounding spaces or control characters"
        );
        ensure!(
            matches!(self.output.as_str(), "Headphones" | "FP Headphones"),
            "Choose a rear or front headphone output"
        );
        ensure!(
            crate::mock_controls::BANDS.contains(&self.gain.as_str()),
            "Unknown headphone gain band"
        );
        ensure!(
            self.impedance_ohms
                .is_none_or(|ohms| (1..=10000).contains(&ohms)),
            "Nominal impedance must be 1–10000 ohms"
        );
        self.limits_cdb.validate()
    }
}
