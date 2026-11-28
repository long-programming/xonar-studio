//! Project a one-shot PipeWire registry dump onto audio objects. Numeric IDs
//! connect objects within a snapshot only. Runtime client properties can contain
//! unrelated paths and environment details, so only selected fields are copied.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    process::Command,
};

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct Routing {
    pub pipewire_version: Option<String>,
    pub wireplumber_version: Option<String>,
    pub clock: BTreeMap<String, Value>,
    pub defaults: BTreeMap<String, Value>,
    pub devices: Vec<Value>,
    pub nodes: Vec<Value>,
    pub ports: Vec<Value>,
    pub links: Vec<Value>,
}

fn fields(source: &Value, keys: &[&str]) -> Value {
    Value::Object(
        keys.iter()
            .filter_map(|key| Some((key.to_string(), source.get(key)?.clone())))
            .collect::<Map<_, _>>(),
    )
}

fn audio_node(props: &Value) -> bool {
    props["media.class"]
        .as_str()
        .is_some_and(|s| s.split('/').any(|part| part == "Audio"))
        || props["media.type"] == "Audio"
}

fn numeric(id: &Value) -> Option<u64> {
    id.as_u64().or_else(|| id.as_str()?.parse().ok())
}

pub fn parse(bytes: &[u8]) -> Result<Routing> {
    let objects: Vec<Value> = serde_json::from_slice(bytes).context("invalid pw-dump JSON")?;
    let mut graph = Routing::default();
    let mut node_ids = BTreeSet::new();
    for o in &objects {
        let i = &o["info"];
        let p = &i["props"];
        match o["type"].as_str().unwrap_or("") {
            "PipeWire:Interface:Core" => {
                graph.pipewire_version = i["version"].as_str().map(String::from)
            }
            "PipeWire:Interface:Client" if p["application.name"] == "WirePlumber" => {
                graph.wireplumber_version = p["application.version"].as_str().map(String::from);
            }
            "PipeWire:Interface:Metadata" => {
                let group = o["props"]["metadata.name"].as_str();
                for m in o["metadata"].as_array().into_iter().flatten() {
                    if m["subject"] != 0 {
                        continue;
                    }
                    let Some(key) = m["key"].as_str() else {
                        continue;
                    };
                    match group {
                        Some("settings") if key.starts_with("clock.") => {
                            graph.clock.insert(key.into(), m["value"].clone());
                        }
                        Some("default")
                            if key.starts_with("default.audio.")
                                || key.starts_with("default.configured.audio.") =>
                        {
                            graph.defaults.insert(key.into(), m["value"].clone());
                        }
                        _ => {}
                    }
                }
            }
            "PipeWire:Interface:Device" if p["media.class"] == "Audio/Device" => {
                graph.devices.push(json!({
                    "id": o["id"], "properties":fields(p,&["device.name","device.description","device.bus-path","api.alsa.card","api.alsa.card.name","device.api"]),
                    "parameters":fields(&i["params"], &["EnumProfile","Profile","EnumRoute","Route"]),
                }));
            }
            "PipeWire:Interface:Node" if audio_node(p) => {
                if let Some(id) = numeric(&o["id"]) {
                    node_ids.insert(id);
                }
                graph.nodes.push(json!({
                    "id":o["id"], "state":i["state"],
                    "properties":fields(p,&["node.name","media.class","device.id","audio.channels","audio.position","audio.rate","application.id","api.alsa.pcm.stream","api.alsa.path"]),
                    "parameters":fields(&i["params"], &["Format","EnumFormat"]),
                    "levels":i["params"]["Props"].as_array().into_iter().flatten().map(|v| fields(v,&["mute","volume","channelVolumes","softVolumes","channelMap"])).collect::<Vec<_>>()
                }));
            }
            _ => {}
        }
    }
    ensure!(
        graph.pipewire_version.is_some(),
        "pw-dump has no identifiable PipeWire core"
    );
    for o in &objects {
        let i = &o["info"];
        match o["type"].as_str() {
            Some("PipeWire:Interface:Port")
                if numeric(&i["props"]["node.id"]).is_some_and(|n| node_ids.contains(&n)) =>
            {
                graph.ports.push(json!({"id":o["id"], "direction":i["direction"],
                    "properties":fields(&i["props"],&["node.id","port.id","port.name","audio.channel","port.monitor","format.dsp"])}));
            }
            Some("PipeWire:Interface:Link")
                if ["output-node-id", "input-node-id"]
                    .iter()
                    .any(|k| numeric(&i[k]).is_some_and(|n| node_ids.contains(&n))) =>
            {
                graph.links.push(json!({"id":o["id"],"info":fields(i,&["output-node-id","output-port-id","input-node-id","input-port-id","state","format"])}));
            }
            _ => {}
        }
    }
    Ok(graph)
}

pub(crate) fn live() -> Result<Routing> {
    let out = Command::new("timeout")
        .args(["-k", "1s", "6s", "pw-dump", "-N"])
        .output()
        .context("starting timeout and pw-dump")?;
    ensure!(
        out.status.success(),
        "pw-dump {}: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr).trim()
    );
    parse(&out.stdout)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn independent_of_registry_order_and_id_encoding() {
        let objects = json!([
            {"type":"PipeWire:Interface:Port","id":51,"info":{"direction":"output","props":{"node.id":"20","port.id":"1","port.name":"FL"}}},
            {"type":"PipeWire:Interface:Link","id":34,"info":{"output-node-id":20,"input-node-id":22,"state":"active"}},
            {"type":"PipeWire:Interface:Node","id":20,"info":{"state":"running","props":{"media.class":"Stream/Output/Audio","node.name":"test","process.env":"private"}}},
            {"type":"PipeWire:Interface:Node","id":99,"info":{"props":{"media.class":"Video/Source"}}},
            {"type":"PipeWire:Interface:Core","info":{"version":"test"}},
            {"type":"PipeWire:Interface:Client","info":{"props":{"application.name":"WirePlumber","application.version":"0.5"}}},
            {"type":"PipeWire:Interface:Metadata","props":{"metadata.name":"default"},"metadata":[
                {"subject":0,"key":"default.audio.sink","value":{"name":"sink"}},{"subject":1,"key":"default.audio.source","value":"unrelated"}]}
        ]);
        let graph = parse(&serde_json::to_vec(&objects).unwrap()).unwrap();
        assert_eq!(
            (graph.nodes.len(), graph.ports.len(), graph.links.len()),
            (1, 1, 1)
        );
        assert_eq!(graph.defaults.len(), 1);
        assert_eq!(graph.wireplumber_version.as_deref(), Some("0.5"));
        assert!(!serde_json::to_string(&graph).unwrap().contains("private"));
    }

    #[test]
    fn malformed_or_missing_core_is_unavailable() {
        for bytes in [b"error".as_slice(), b"[]", br#"[{"type":"bad"}]"#] {
            assert!(parse(bytes).is_err());
        }
    }
}
