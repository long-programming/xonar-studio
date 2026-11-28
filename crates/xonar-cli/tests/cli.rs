use serde_json::Value;
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xonarctl"))
        .env("PATH", "/nonexistent")
        .env("XDG_RUNTIME_DIR", "/nonexistent")
        .args(args)
        .output()
        .unwrap()
}

fn success(args: &[&str]) -> Value {
    let out = run(args);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

#[test]
fn snapshot_by_id_or_nonzero_index() {
    let by_id = success(&["--mock", "controls", "--card", "STX", "--json"]);
    let by_index = success(&["controls", "--json", "--card", "3", "--mock"]);
    assert_eq!(by_id, by_index);
    assert_eq!(by_id["source"], "mock");
    assert_eq!(by_id["card"]["index"], 3);
    let controls = by_id["controls"].as_array().unwrap();
    assert_eq!(controls.len(), 25);
    let ctl = |id| {
        controls
            .iter()
            .find(|c| c["numid"].as_i64() == Some(id))
            .unwrap()
    };
    assert_eq!(ctl(1)["db"]["min_cdb"], -6000);
    assert_eq!(ctl(1)["db"]["step_cdb"], 50);
    assert_eq!(ctl(1)["db"]["current_cdb"][0], -4150);
    assert_eq!(ctl(6)["info"]["inactive"], true);
    assert_eq!(ctl(5)["value"]["status"][0], 62);
    assert_eq!(ctl(22)["info"]["domain"]["items"][2], "FP Headphones");
    assert_eq!(
        ctl(23)["info"]["domain"]["items"].as_array().unwrap().len(),
        4
    );
}

#[test]
fn all_read_commands_work_offline() {
    for args in [
        vec!["cards", "--json", "--mock"],
        vec!["routing", "--json", "--mock"],
        vec!["--json", "--mock"],
    ] {
        let v = success(&args);
        assert_eq!(v["schema_version"], 1);
        assert_eq!(v["source"], "mock");
    }
    let text = run(&["controls", "--card", "STX", "--mock"]);
    assert!(
        String::from_utf8(text.stdout)
            .unwrap()
            .contains("IEC958 Playback PCM Stream")
    );
}

#[test]
fn reject_unknown_card_and_mutating_arguments() {
    assert_eq!(
        run(&["controls", "--card", "HDMI", "--mock"]).status.code(),
        Some(1)
    );
    for args in [
        vec!["set", "--mock"],
        vec!["controls", "--mock"],
        vec!["report", "--card", "0", "--mock"],
        vec!["controls", "--card", "--mock"],
        vec!["routing", "--json", "unexpected"],
    ] {
        assert_eq!(run(&args).status.code(), Some(2));
    }
}
