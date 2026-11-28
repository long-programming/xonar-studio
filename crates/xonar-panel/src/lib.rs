//! Presentation model shared by live discovery and offline replay.
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::{collections::BTreeMap, path::Path};
use xonar_discovery::{Backend, Card, Control, Domain, Linux, Mock, Routing};

fn id(v: &Value) -> Option<u64> {
    v.as_u64().or_else(|| v.as_str()?.parse().ok())
}

fn mixer<'a>(controls: &'a [Control], name: &str) -> Option<&'a Control> {
    controls.iter().find(|c| {
        c.name == name
            && c.interface.eq_ignore_ascii_case("mixer")
            && c.index == 0
            && c.device == 0
            && c.subdevice == 0
            && c.errors.is_empty()
    })
}

fn enum_value<'a>(controls: &'a [Control], name: &str) -> Option<&'a str> {
    let c = mixer(controls, name)?;
    let Domain::Enumerated { items } = &c.info.as_ref()?.domain else {
        return None;
    };
    items
        .get(c.value.as_ref()?.get(0)?.as_u64()? as usize)
        .map(String::as_str)
}

fn switch(controls: &[Control], name: &str) -> Option<bool> {
    mixer(controls, name)?.value.as_ref()?.get(0)?.as_bool()
}

fn desktop(card: &Card, graph: &Routing) -> Option<Value> {
    let slot = card.pci_slot.as_ref().map(|s| format!("pci-{s}"));
    let device = graph.devices.iter().find(|d| {
        let p = &d["properties"];
        match (slot.as_deref(), p["device.bus-path"].as_str()) {
            (Some(a), Some(b)) => a == b,
            _ => id(&p["api.alsa.card"]) == Some(u64::from(card.index)),
        }
    })?;
    let device_id = id(&device["id"])?;
    let params = &device["parameters"];
    let names = |k: &str| {
        params[k]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|v| k != "Route" || v["direction"].as_str() != Some("Input"))
            .filter_map(|p| p["description"].as_str().or(p["name"].as_str()))
            .collect::<Vec<_>>()
    };
    let default = graph
        .defaults
        .get("default.audio.sink")
        .and_then(|v| v["name"].as_str());
    let mut outputs = Vec::new();
    for n in &graph.nodes {
        let p = &n["properties"];
        if p["media.class"] != "Audio/Sink" || id(&p["device.id"]) != Some(device_id) {
            continue;
        }
        let level = |key: &str| n["levels"].as_array()?.iter().find_map(|l| l.get(key));
        let name = p["node.name"].as_str();
        // SPA volumes are linear gain. Plasma's PulseAudio-compatible scale is cubic.
        let percent = level("channelVolumes")
            .and_then(Value::as_array)
            .map(|vols| {
                vols.iter()
                    .filter_map(Value::as_f64)
                    .filter(|v| *v >= 0.)
                    .map(|v| (100. * v.cbrt()).round() as i64)
                    .collect::<Vec<_>>()
            });
        outputs.push(
            json!({"name":name,"state":n["state"],"default":default.zip(name).map(|(a,b)|a==b),
            "muted":level("mute"),"percent":percent,"format":n["parameters"]["Format"].get(0)}),
        );
    }
    Some(json!({"profiles":names("Profile"),"routes":names("Route"),"outputs":outputs}))
}

pub fn model(backend: &dyn Backend, mock: bool) -> Value {
    build_model(backend, mock, false)
}

pub fn observe() -> Value {
    build_model(&Linux, false, true)
}

fn build_model(backend: &dyn Backend, mock: bool, observe_gain: bool) -> Value {
    let mut errors = Vec::new();
    let cards = backend.cards().unwrap_or_else(|e| {
        errors.push(format!("ALSA discovery: {e:#}"));
        Vec::new()
    });
    let graph = backend
        .routing()
        .map_err(|e| errors.push(format!("PipeWire: {e:#}")))
        .ok();
    let mut devices = Vec::new();
    for card in cards.into_iter().filter(|c| c.essence_stx) {
        let controls = backend.controls(&card).unwrap_or_else(|e| {
            errors.push(format!("{}: {e:#}", card.id));
            Vec::new()
        });
        for c in &controls {
            for e in &c.errors {
                errors.push(format!("{} · {}: {e}", card.id, c.name));
            }
        }
        let gains = mixer(&controls, "Master Playback Volume")
            .and_then(|c| c.db.as_ref())
            .map(|d| &d.current_cdb);
        let pcm: BTreeMap<_, _> = card
            .pcm_hw_params
            .iter()
            .filter(|(k, _)| k.split('/').next().is_some_and(|p| p.ends_with('p')))
            .collect();
        let mut device = json!({"id":card.id, "index":card.index,"slot":card.pci_slot,"driver":card.driver,
            "gain":enum_value(&controls,"Headphones Impedance Playback Enum"),
            "output":enum_value(&controls,"Analog Output"),"masterCdb":gains,
            "masterOn":switch(&controls,"Master Playback Switch"),
            "filter":enum_value(&controls,"DAC Filter Playback Enum"),"deemphasis":switch(&controls,"De-emphasis Playback Switch"),
            "inputMonitors": xonar_discovery::stx_settings::input_monitors(&controls),
            "antipop":card.antipop_parameters,"pcm":pcm,"session":graph.as_ref().and_then(|g|desktop(&card,g))});
        if observe_gain {
            device["gainContext"] = graph
                .as_ref()
                .and_then(|g| {
                    xonar_discovery::hardware_settings::gain_observation(&card, &controls, g)
                })
                .unwrap_or(Value::Null);
        }
        devices.push(device);
    }
    devices.sort_by(|a, b| {
        a["slot"]
            .as_str()
            .cmp(&b["slot"].as_str())
            .then(a["id"].as_str().cmp(&b["id"].as_str()))
    });
    json!({"mock":mock,"cards":devices,"errors":errors,"clock":graph.as_ref().and_then(|g|g.clock.get("clock.rate")),
        "pipewire":graph.as_ref().and_then(|g|g.pipewire_version.as_ref()),"wireplumber":graph.as_ref().and_then(|g|g.wireplumber_version.as_ref())})
}

pub fn snapshot(mock: bool, fixture: Option<&Path>) -> Result<Value> {
    if let Some(path) = fixture {
        let bytes = std::fs::read(path)
            .with_context(|| format!("reading mock fixture {}", path.display()))?;
        Ok(model(&Mock::from_json(&bytes)?, true))
    } else if mock {
        Ok(model(&Mock::example()?, true))
    } else {
        Ok(model(&Linux, false))
    }
}
