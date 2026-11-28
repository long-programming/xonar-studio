use anyhow::{Result, bail};
use serde_json::{Value, json};
use xonar_discovery::{Backend, Card, Control, Mock, Routing};
use xonar_panel::model;

struct Desktop {
    hardware: Mock,
    graph: Option<Routing>,
    removed: bool,
}

impl Backend for Desktop {
    fn kernel(&self) -> Result<String> {
        self.hardware.kernel()
    }
    fn cards(&self) -> Result<Vec<Card>> {
        if self.removed {
            Ok(Vec::new())
        } else {
            self.hardware.cards()
        }
    }
    fn controls(&self, c: &Card) -> Result<Vec<Control>> {
        self.hardware.controls(c)
    }
    fn routing(&self) -> Result<Routing> {
        match &self.graph {
            Some(g) => Ok(g.clone()),
            None => bail!("session unavailable"),
        }
    }
}

#[test]
fn follows_desktop_volume_mute_and_default_independently_of_hardware() {
    let mock = Mock::example().unwrap();
    let mut graph = mock.routing().unwrap();
    graph.nodes[0]["properties"]["device.id"] = json!("8");
    graph.nodes[0]["levels"] = json!([{"mute":true,"channelVolumes":[0.008,0.125]}]);
    graph.devices[0]["parameters"]["Route"] =
        json!([{"direction":"Input","name":"mic"},{"direction":"Output","name":"rear"}]);
    let mut desktop = Desktop {
        hardware: mock,
        graph: Some(graph),
        removed: false,
    };
    let first = model(&desktop, true);
    let c = &first["cards"][0];
    let output = &c["session"]["outputs"][0];
    assert_eq!(output["percent"], json!([20, 50]));
    assert_eq!(output["muted"], true);
    assert_eq!(output["default"], true);
    assert_eq!(c["masterOn"], true);
    assert_eq!(c["session"]["routes"], json!(["rear"]));
    let g = desktop.graph.as_mut().unwrap();
    g.defaults
        .insert("default.audio.sink".into(), json!({"name":"hdmi"}));
    g.nodes[0]["levels"][0]["mute"] = json!(false);
    let next = model(&desktop, true);
    assert_eq!(next["cards"][0]["session"]["outputs"][0]["default"], false);
    assert_eq!(next["cards"][0]["session"]["outputs"][0]["muted"], false);
    assert_eq!(c["masterCdb"], next["cards"][0]["masterCdb"]);
}

#[test]
fn wrong_pci_slot_at_recycled_index_never_supplies_session_status() {
    let mock = Mock::example().unwrap();
    let mut g = mock.routing().unwrap();
    g.devices[0]["properties"]["device.bus-path"] = json!("pci-0000:ff:00.0");
    let mut desktop = Desktop {
        hardware: mock,
        graph: Some(g),
        removed: false,
    };
    assert_eq!(model(&desktop, true)["cards"][0]["session"], Value::Null);
    desktop.graph = None;
    let partial = model(&desktop, true);
    assert_eq!(partial["cards"][0]["output"], "Speakers");
    assert!(!partial["errors"].as_array().unwrap().is_empty());
    desktop.removed = true;
    assert_eq!(model(&desktop, true)["cards"], json!([]));
}
