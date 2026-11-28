//! Snapshot-only interfaces used by the command line and by future UI clients.
mod alsa;
pub mod hardware_settings;
mod linux;
pub mod mock_controls;
pub mod profiles;
pub mod routing;
pub mod stx_settings;

use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub use linux::Linux;
pub use routing::Routing;

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Card {
    pub index: u32,
    pub id: String,
    pub pci_slot: Option<String>,
    pub pci_id: Option<String>,
    pub subsystem_id: Option<String>,
    pub essence_stx: bool,
    pub driver: Option<String>,
    pub module_srcversion: Option<String>,
    pub antipop_parameters: BTreeMap<String, String>,
    /// Keys are ALSA PCM and substream directory names, e.g. pcm0p/sub0.
    pub pcm_hw_params: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Domain {
    Boolean,
    Integer { min: i64, max: i64, step: i64 },
    Integer64 { min: i64, max: i64, step: i64 },
    Enumerated { items: Vec<String> },
    Bytes,
    Iec958,
    Unknown { code: u32 },
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct ElementInfo {
    pub count: u32,
    pub domain: Domain,
    pub readable: bool,
    pub writable: bool,
    pub inactive: bool,
    pub volatile: bool,
    pub tlv_readable: bool,
    pub tlv_writable: bool,
    pub tlv_commandable: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct DbScale {
    /// All gain fields are hundredths of a dB. ALSA's mute sentinel is -9999999.
    pub min_cdb: i64,
    pub max_cdb: i64,
    pub step_cdb: Option<u32>,
    pub mute_at_min: Option<bool>,
    pub current_cdb: Vec<i64>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Control {
    pub numid: u32,
    pub interface: String,
    pub device: u32,
    pub subdevice: u32,
    pub name: String,
    pub index: u32,
    pub info: Option<ElementInfo>,
    pub value: Option<Value>,
    pub tlv_words: Option<Vec<u32>>,
    pub db: Option<DbScale>,
    pub errors: Vec<String>,
}

pub trait Backend {
    fn kernel(&self) -> Result<String>;
    fn cards(&self) -> Result<Vec<Card>>;
    fn controls(&self, card: &Card) -> Result<Vec<Control>>;
    fn routing(&self) -> Result<Routing>;
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Inventory {
    pub card: Card,
    pub controls: Vec<Control>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Report {
    pub schema_version: u32,
    pub source: String,
    pub kernel: Option<String>,
    pub devices: Vec<Inventory>,
    pub routing: Option<Routing>,
    pub errors: Vec<String>,
}

impl Report {
    pub fn complete(&self) -> bool {
        self.kernel.is_some()
            && self.routing.is_some()
            && self.errors.is_empty()
            && self
                .devices
                .iter()
                .all(|d| d.error.is_none() && d.controls.iter().all(|c| c.errors.is_empty()))
    }
}

pub fn capture(backend: &dyn Backend, source: &str) -> Report {
    let mut errors = Vec::new();
    let kernel = backend
        .kernel()
        .map_err(|e| errors.push(format!("kernel: {e:#}")))
        .ok();
    let cards = backend.cards().unwrap_or_else(|e| {
        errors.push(format!("cards: {e:#}"));
        Vec::new()
    });
    let devices = cards
        .into_iter()
        .map(|card| {
            let (controls, error) = match backend.controls(&card) {
                Ok(controls) => (controls, None),
                Err(e) => (Vec::new(), Some(format!("{e:#}"))),
            };
            Inventory {
                card,
                controls,
                error,
            }
        })
        .collect();
    let routing = backend
        .routing()
        .map_err(|e| errors.push(format!("routing: {e:#}")))
        .ok();
    Report {
        schema_version: 1,
        source: source.into(),
        kernel,
        devices,
        routing,
        errors,
    }
}

pub fn select<'a>(cards: &'a [Card], selector: &str) -> Result<&'a Card> {
    cards
        .iter()
        .find(|c| c.id == selector)
        .or_else(|| {
            cards
                .iter()
                .find(|c| Some(c.index) == selector.parse().ok())
        })
        .ok_or_else(|| anyhow!("no ALSA card matches {selector:?}"))
}

/// Deterministic, memory-only backend. Fixture selection never opens a device.
pub struct Mock(Report);

impl Mock {
    pub fn from_json(bytes: &[u8]) -> Result<Self> {
        let report: Report = serde_json::from_slice(bytes)?;
        if report.schema_version != 1 || !report.complete() {
            bail!("expected a complete schema-v1 fixture")
        }
        Ok(Self(report))
    }

    pub fn example() -> Result<Self> {
        Self::from_json(include_bytes!("../../../tests/fixtures/stx.json"))
    }
}

impl Backend for Mock {
    fn kernel(&self) -> Result<String> {
        self.0
            .kernel
            .clone()
            .ok_or_else(|| anyhow!("missing kernel"))
    }
    fn cards(&self) -> Result<Vec<Card>> {
        Ok(self.0.devices.iter().map(|d| d.card.clone()).collect())
    }
    fn controls(&self, card: &Card) -> Result<Vec<Control>> {
        self.0
            .devices
            .iter()
            .find(|d| d.card.id == card.id)
            .map(|d| d.controls.clone())
            .ok_or_else(|| anyhow!("card absent from fixture"))
    }
    fn routing(&self) -> Result<Routing> {
        self.0
            .routing
            .clone()
            .ok_or_else(|| anyhow!("routing absent from fixture"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Unavailable(Mock);
    impl Backend for Unavailable {
        fn kernel(&self) -> Result<String> {
            self.0.kernel()
        }
        fn cards(&self) -> Result<Vec<Card>> {
            let mut cards = self.0.cards()?;
            let mut second = cards[0].clone();
            second.index = 6;
            second.id = "Removed".into();
            cards.push(second);
            Ok(cards)
        }
        fn controls(&self, c: &Card) -> Result<Vec<Control>> {
            self.0.controls(c)
        }
        fn routing(&self) -> Result<Routing> {
            bail!("PipeWire unavailable")
        }
    }

    #[test]
    fn partial_results_keep_successful_devices() {
        let report = capture(&Unavailable(Mock::example().unwrap()), "mock");
        assert!(!report.complete());
        assert_eq!(report.devices[0].controls.len(), 25);
        assert!(report.devices[1].error.is_some());
        assert!(report.routing.is_none());
        assert!(
            report
                .errors
                .iter()
                .any(|s| s.contains("PipeWire unavailable"))
        );
    }

    #[test]
    fn schema_round_trips_and_rejects_unknown_versions() {
        let m = Mock::example().unwrap();
        let r = capture(&m, "mock");
        let mut json = serde_json::to_value(&r).unwrap();
        assert!(Mock::from_json(&serde_json::to_vec(&json).unwrap()).is_ok());
        json["schema_version"] = 9.into();
        assert!(Mock::from_json(&serde_json::to_vec(&json).unwrap()).is_err());
        json["schema_version"] = 1.into();
        json["routing"] = Value::Null;
        assert!(Mock::from_json(&serde_json::to_vec(&json).unwrap()).is_err());
    }
}
