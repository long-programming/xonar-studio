use super::*;

const SLOT: &str = "0000:02:04.0";

fn device(output: usize, gain: usize, on: bool, levels: [i64; 2]) -> GuardedMock {
    let mut m = Mock::example().unwrap();
    let inv = &mut m.0.devices[0];
    let (e, _) = read(inv).unwrap();
    inv.controls[e.output].value = Some(json!([output]));
    inv.controls[e.gain].value = Some(json!([gain]));
    inv.controls[e.master].value = Some(json!([on]));
    inv.controls[e.volume].value = Some(json!(levels));
    inv.controls[e.volume].db.as_mut().unwrap().current_cdb = levels.map(cdb).to_vec();
    let params = &mut m.0.routing.as_mut().unwrap().devices[0]["parameters"];
    params["Route"] = json!([{"name":"mic","direction":"Input"}, params["EnumRoute"][output]]);
    GuardedMock::new(m)
}
fn state(m: &GuardedMock) -> State {
    read(&m.backend.0.devices[0]).unwrap().1
}
fn finish(m: &mut GuardedMock) {
    for _ in 0..40 {
        if m.phase().is_none() {
            return;
        }
        assert!(!state(m).on);
        m.step().unwrap();
    }
    panic!("transaction did not settle");
}
fn switch(m: &mut GuardedMock, output: usize) {
    m.request(SLOT, "STX", Request::Output(OUTPUTS[output].into()))
        .unwrap();
}

#[test]
fn all_route_pairs_preserve_mute_bound_both_channels_and_verify_graph() {
    for source in 0..3 {
        for (target, route) in ROUTES.iter().enumerate().filter(|(n, _)| *n != source) {
            for on in [false, true] {
                let mut m = device(source, 0, on, [255, 145]);
                assert_eq!(state(&m).levels, [255, 145]); // discovery doesn't clamp or promote
                switch(&mut m, target);
                let mut last = state(&m);
                while m.phase().is_some() {
                    assert!(!last.on);
                    m.step().unwrap();
                    let next = state(&m);
                    if last.output != next.output {
                        assert_eq!(last.levels, [FLOOR; 2]);
                        assert!(!next.on);
                    }
                    for i in 0..2 {
                        assert!((last.levels[i] - next.levels[i]).abs() <= RAMP_STEP);
                    }
                    last = next;
                }
                assert_eq!(
                    last,
                    State {
                        output: target,
                        gain: 0,
                        on,
                        levels: [ceiling(target, 0), 145]
                    }
                );
                let active =
                    &m.backend.0.routing.as_ref().unwrap().devices[0]["parameters"]["Route"];
                assert_eq!(active[0]["name"], "mic");
                assert_eq!(active[1]["name"], *route);
            }
        }
    }
}

#[test]
fn every_headphone_gain_pair_requires_explicit_unmute_on_increase() {
    for output in [1, 2] {
        for start in 0..4 {
            for (target, label) in BANDS.iter().enumerate() {
                let mut m = device(output, start, true, [255, 150]);
                m.request(SLOT, "STX", Request::Gain(label.to_string()))
                    .unwrap();
                finish(&mut m);
                let s = state(&m);
                assert_eq!(s.gain, target);
                assert_eq!(s.on, target <= start);
                if target != start {
                    assert_eq!(s.levels, [ceiling(output, target), 150]);
                }
            }
        }
    }
    let mut m = device(0, 3, true, [255, 255]);
    switch(&mut m, 2);
    finish(&mut m);
    assert!(!state(&m).on);
    m.request(SLOT, "STX", Request::Mute(false)).unwrap();
    finish(&mut m);
    assert_eq!(state(&m).levels, [165, 165]);
    assert!(state(&m).on);
}

#[test]
fn cancel_or_emergency_mute_at_every_tick_never_resumes_or_unmutes() {
    for interrupt_with_mute in [false, true] {
        for step in 0..40 {
            let mut m = device(0, 0, true, [255, 175]);
            switch(&mut m, 1);
            for _ in 0..step {
                m.step().unwrap();
            }
            if m.phase().is_none() {
                break;
            }
            let before = state(&m);
            if interrupt_with_mute {
                m.request(SLOT, "STX", Request::Mute(true)).unwrap();
            } else {
                m.cancel();
            }
            for _ in 0..3 {
                m.step().unwrap();
            }
            assert_eq!(state(&m), before);
            assert!(!before.on && m.phase().is_none());
        }
    }
}

#[test]
fn failed_control_or_graph_readback_consumes_pending_restore() {
    for phase in [
        Phase::Attenuate,
        Phase::Apply,
        Phase::Verify,
        Phase::Restore,
        Phase::Release,
    ] {
        let mut m = device(0, 0, true, [180, 170]);
        switch(&mut m, 1);
        while m.pending.as_ref().unwrap().phase != phase {
            m.step().unwrap();
        }
        let (e, _) = read(&m.backend.0.devices[0]).unwrap();
        m.backend.0.devices[0].controls[e.gain].value = Some(json!([3]));
        assert!(m.step().is_err());
        assert!(m.phase().is_none());
        assert_eq!(state(&m).gain, 3);
        assert!(!state(&m).on);
    }
    for phase in [Phase::Verify, Phase::Release] {
        let mut m = device(0, 0, true, [180, 170]);
        switch(&mut m, 1);
        while m.pending.as_ref().unwrap().phase != phase {
            m.step().unwrap();
        }
        m.backend.0.routing.as_mut().unwrap().devices[0]["parameters"]["Route"][1]["name"] =
            json!("external");
        assert!(m.step().is_err());
        assert!(m.phase().is_none() && !state(&m).on);
    }
}

#[test]
fn invalid_or_competing_actions_never_start_a_second_write() {
    let mut m = device(0, 0, true, [190, 165]);
    let before = state(&m);
    for action in [
        Request::Gain(BANDS[1].into()),
        Request::Output("line".into()),
    ] {
        assert!(m.request(SLOT, "STX", action).is_err());
    }
    assert!(m.request(SLOT, "OTHER", Request::Mute(true)).is_err());
    assert_eq!(state(&m), before);
    switch(&mut m, 1);
    assert!(m.request(SLOT, "STX", Request::Mute(false)).is_err());
    assert!(
        m.request(SLOT, "STX", Request::Output(OUTPUTS[2].into()))
            .is_err()
    );
    finish(&mut m);
    assert_eq!(state(&m).output, 1);
    let (e, _) = read(&m.backend.0.devices[0]).unwrap();
    m.backend.0.devices[0].controls[e.volume]
        .db
        .as_mut()
        .unwrap()
        .step_cdb = Some(100);
    assert!(m.choices(SLOT, "STX").is_err());
    assert!(
        m.request(SLOT, "STX", Request::Output(OUTPUTS[0].into()))
            .is_err()
    );
}
#[test]
fn unavailable_route_and_subsystem_mismatch_leave_initial_state_alone() {
    let mut m = device(0, 0, true, [210, 210]);
    let before = state(&m);
    m.backend.0.routing.as_mut().unwrap().devices[0]["parameters"]["EnumRoute"][1]["available"] =
        json!("no");
    assert!(
        m.request(SLOT, "STX", Request::Output(OUTPUTS[1].into()))
            .is_err()
    );
    m.backend.0.devices[0].card.subsystem_id = Some("1043:0000".into());
    assert!(m.request(SLOT, "STX", Request::Mute(true)).is_err());
    assert_eq!(state(&m), before);
}

#[test]
fn interrupted_gain_and_unmute_never_finish_in_the_background() {
    for change_gain in [false, true] {
        for ticks in 0..40 {
            let mut m = device(2, 2, change_gain, [255, 144]);
            let request = if change_gain {
                Request::Gain(BANDS[1].into())
            } else {
                Request::Mute(false)
            };
            m.request(SLOT, "STX", request).unwrap();
            for _ in 0..ticks {
                m.step().unwrap();
            }
            if m.phase().is_none() {
                assert!(state(&m).on);
                assert_eq!(state(&m).levels, [ceiling(2, state(&m).gain), 144]);
                break;
            }
            let stopped = state(&m);
            m.cancel();
            m.step().unwrap();
            assert_eq!(state(&m), stopped);
            assert!(!stopped.on);
        }
    }
}

#[test]
fn an_inconsistent_graph_blocks_unmute_but_accepts_a_master_mute() {
    let mut m = device(1, 1, true, [210, 210]);
    m.backend.0.routing.as_mut().unwrap().devices[0]["parameters"]["Route"][1]["name"] =
        json!("front-headphones");
    m.request(SLOT, "STX", Request::Mute(true)).unwrap();
    let muted = state(&m);
    assert!(!muted.on);
    assert!(m.request(SLOT, "STX", Request::Mute(false)).is_err());
    assert!(
        m.request(SLOT, "STX", Request::Gain(BANDS[2].into()))
            .is_err()
    );
    assert_eq!(state(&m), muted);
}

#[test]
fn archived_stx_report_switches_offline_preserving_active_route_properties() {
    let captured = include_bytes!("../../../../docs/evidence/chupacabra.json");
    let mut m = GuardedMock::new(Mock::from_json(captured).unwrap());
    let (original, device) = {
        let binding = m.route(SLOT, 0, 1).unwrap();
        (binding.observed, binding.device)
    };
    for (i, label) in ACP_ROUTES.iter().enumerate().skip(1) {
        switch(&mut m, i);
        finish(&mut m);
        let current =
            &m.backend.0.routing.as_ref().unwrap().devices[device]["parameters"]["Route"][0];
        assert_eq!(current["name"], *label);
        for key in ["device", "props", "profile", "save"] {
            assert_eq!(current[key], original[key]);
        }
    }
}

#[test]
fn one_sided_switch_readback_keeps_the_simulated_master_muted() {
    for undo_hardware in [false, true] {
        let mut m = device(0, 0, true, [210, 170]);
        switch(&mut m, 1);
        while m.pending.as_ref().unwrap().phase != Phase::Verify {
            m.step().unwrap();
        }
        if undo_hardware {
            let (e, _) = read(&m.backend.0.devices[0]).unwrap();
            m.backend.0.devices[0].controls[e.output].value = Some(json!([0]));
        } else {
            m.backend.0.routing.as_mut().unwrap().devices[0]["parameters"]["Route"][1]["name"] =
                json!("speaker");
        }
        assert!(m.step().is_err());
        assert!(m.phase().is_none());
        assert!(!state(&m).on);
        assert_eq!(state(&m).levels, [FLOOR; 2]);
    }
}

fn set(m: &mut GuardedMock, control: Setting, value: Value) -> Result<&'static str> {
    m.request(SLOT, "STX", Request::Setting { control, value })
}

#[test]
fn dac_and_monitor_changes_survive_readback_and_preserve_other_controls() {
    use Setting::*;
    for mock in [
        Mock::example().unwrap(),
        Mock::from_json(include_bytes!("../../../../docs/evidence/chupacabra.json")).unwrap(),
    ] {
        let mut m = GuardedMock::new(mock);
        let graph = json!(&m.backend.0.routing);
        for (setting, value, expected, leave_muted) in [
            (Filter, json!("Slow Roll-off"), 1, false),
            (Filter, json!("Sharp Roll-off"), 0, false),
            (Deemphasis, json!(true), 1, false),
            (Deemphasis, json!(false), 0, false),
            (AnalogMonitorLevel, json!(-600), -600, false),
            (AnalogMonitor, json!(true), 1, true),
            (AnalogMonitorLevel, json!(0), 0, true),
            (AnalogMonitorLevel, json!(-600), -600, false),
            (AnalogMonitor, json!(false), 0, false),
            (AnalogMonitorLevel, json!(0), 0, false),
            (DigitalMonitorLevel, json!(-600), -600, false),
            (DigitalMonitor, json!(true), 1, true),
            (DigitalMonitorLevel, json!(0), 0, true),
            (DigitalMonitor, json!(false), 0, false),
        ] {
            let initial = state(&m);
            let previous = m.backend.0.devices[0].controls.clone();
            let (target, _) = setting.read(&previous, true).unwrap();
            let (e, _) = read(&m.backend.0.devices[0]).unwrap();
            set(&mut m, setting, value).unwrap();
            assert!(!state(&m).on && m.phase().is_some());
            while m.pending.as_ref().unwrap().phase != Phase::Verify {
                m.step().unwrap();
            }
            assert_eq!(state(&m).levels, [FLOOR; 2]);
            assert_eq!(
                setting
                    .read(&m.backend.0.devices[0].controls, true)
                    .unwrap()
                    .1,
                expected
            );
            finish(&mut m);
            assert_eq!(
                state(&m),
                State {
                    on: !leave_muted,
                    ..initial
                }
            );
            for (i, old) in previous
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != target && *i != e.master)
            {
                assert_eq!(
                    json!(old),
                    json!(&m.backend.0.devices[0].controls[i]),
                    "unrelated control {}",
                    old.name
                );
            }
            assert_eq!(json!(&m.backend.0.routing), graph);
            if leave_muted {
                m.request(SLOT, "STX", Request::Mute(false)).unwrap();
                finish(&mut m);
            }
        }
    }
}

#[test]
fn all_settings_cancel_at_each_phase_and_never_replay() {
    use Setting::*;
    for (setting, value) in [
        (Filter, json!("Slow Roll-off")),
        (Deemphasis, json!(true)),
        (AnalogMonitor, json!(true)),
        (DigitalMonitor, json!(true)),
        (AnalogMonitorLevel, json!(-600)),
        (DigitalMonitorLevel, json!(-600)),
    ] {
        for phase in [
            Phase::Attenuate,
            Phase::Apply,
            Phase::Verify,
            Phase::Restore,
            Phase::Release,
        ] {
            let mut m = device(0, 0, true, [185, 163]);
            let old = setting
                .read(&m.backend.0.devices[0].controls, true)
                .unwrap()
                .1;
            set(&mut m, setting, value.clone()).unwrap();
            while m.pending.as_ref().unwrap().phase != phase {
                m.step().unwrap();
            }
            m.cancel();
            let stopped = json!(&m.backend.0);
            m.step().unwrap();
            assert_eq!(json!(&m.backend.0), stopped);
            assert!(m.phase().is_none() && !state(&m).on);
            let expected = if matches!(phase, Phase::Attenuate | Phase::Apply) {
                old
            } else {
                setting.target(&value).unwrap()
            };
            assert_eq!(
                setting
                    .read(&m.backend.0.devices[0].controls, true)
                    .unwrap()
                    .1,
                expected
            );
        }
    }
}

#[test]
fn invalid_settings_are_local_to_the_affected_capability() {
    use Setting::*;
    let mut m = device(0, 0, false, [155, 175]);
    let initial = state(&m);
    for (setting, value) in [
        (Filter, json!("Sharp")),
        (Deemphasis, json!(1)),
        (AnalogMonitor, json!("off")),
        (DigitalMonitorLevel, json!(-300)),
    ] {
        assert!(set(&mut m, setting, value).is_err());
        assert_eq!(state(&m), initial);
        assert!(m.phase().is_none());
    }
    let controls = &mut m.backend.0.devices[0].controls;
    let (idx, _) = AnalogMonitorLevel.read(controls, true).unwrap();
    controls[idx].db.as_mut().unwrap().current_cdb[0] = -600;
    let (idx, _) = Filter.read(controls, true).unwrap();
    controls[idx].info.as_mut().unwrap().writable = false;
    controls.retain(|c| c.name != "De-emphasis Playback Switch");
    let opts = m.choices(SLOT, "STX").unwrap();
    assert_eq!(opts["filters"], json!([]));
    assert_eq!(opts["deemphasis"], false);
    assert_eq!(opts["monitors"]["analog"]["level"], false);
    assert_eq!(opts["monitors"]["digital"]["level"], true);
    assert!(set(&mut m, AnalogMonitor, json!(true)).is_err());
    assert!(set(&mut m, Filter, json!("Slow Roll-off")).is_err());
    assert!(set(&mut m, Deemphasis, json!(true)).is_err());
    set(&mut m, DigitalMonitorLevel, json!(-600)).unwrap();
    finish(&mut m);
    assert_eq!(state(&m), initial);
    switch(&mut m, 1);
    finish(&mut m);
    assert_eq!(state(&m).output, 1);
}

#[test]
fn changes_to_target_peer_or_dac_readback_abort_without_releasing_mute() {
    use Setting::*;
    for (changed, external) in [
        (AnalogMonitor, 0),
        (AnalogMonitorLevel, -600),
        (Filter, 1),
        (Deemphasis, 1),
        (DigitalMonitor, 1),
    ] {
        let mut m = device(0, 0, true, [170, 185]);
        set(&mut m, AnalogMonitor, json!(true)).unwrap();
        while m.pending.as_ref().unwrap().phase != Phase::Release {
            m.step().unwrap();
        }
        changed
            .apply_to_mock(&mut m.backend.0.devices[0].controls, external)
            .unwrap();
        let observed = json!(&m.backend.0);
        assert!(m.step().is_err());
        m.step().unwrap();
        assert_eq!(json!(&m.backend.0), observed);
        assert!(m.phase().is_none() && !state(&m).on);
    }
}

#[test]
fn monitor_status_distinguishes_missing_off_and_zero_db_on_both_paths() {
    use crate::stx_settings::input_monitors;
    use Setting::*;
    let mut m = device(0, 0, true, [180, 165]);
    let controls = &mut m.backend.0.devices[0].controls;
    AnalogMonitor.apply_to_mock(controls, 1).unwrap();
    AnalogMonitorLevel.apply_to_mock(controls, -600).unwrap();
    DigitalMonitor.apply_to_mock(controls, 1).unwrap();
    assert_eq!(
        input_monitors(controls),
        json!({
            "analog":{"enabled":true,"levelCdb":-600},
            "digital":{"enabled":true,"levelCdb":0}
        })
    );
    DigitalMonitor.apply_to_mock(controls, 0).unwrap();
    let (i, _) = DigitalMonitorLevel.read(controls, true).unwrap();
    controls[i].info.as_mut().unwrap().writable = false;
    let (i, _) = AnalogMonitor.read(controls, true).unwrap();
    controls[i].info.as_mut().unwrap().inactive = true;
    controls.retain(|c| c.name != "Analog Input Monitor Playback Volume");
    assert_eq!(
        input_monitors(controls),
        json!({
            "analog":{"enabled":null,"levelCdb":null},
            "digital":{"enabled":false,"levelCdb":0}
        })
    );
    let opts = m.choices(SLOT, "STX").unwrap();
    assert_eq!(
        opts["monitors"]["digital"],
        json!({"toggle":true,"level":false})
    );
    assert_eq!(
        opts["monitors"]["analog"],
        json!({"toggle":false,"level":false})
    );
}

fn profile(output: usize, gain: usize, limits: Limits) -> Profile {
    Profile {
        schema_version: 1,
        device: "xonar-essence-stx".into(),
        name: "Session headphones".into(),
        output: OUTPUTS[output].into(),
        gain: BANDS[gain].into(),
        limits_cdb: limits,
        impedance_ohms: Some(50),
    }
}

#[test]
fn profiles_switch_both_controls_at_floor_and_commit_limits_after_readback() {
    let limits = Limits {
        speakers: -2450,
        rear_headphones: -5250,
        front_headphones: -3200,
    };
    for start in 0..3 {
        for output in 1..3 {
            for gain in 0..4 {
                let mut dev = device(start, 1, true, [255, 142]);
                dev.request(SLOT, "STX", Request::Profile(profile(output, gain, limits)))
                    .unwrap();
                while dev.phase().is_some() {
                    let before = state(&dev);
                    let choices = dev.choices(SLOT, "STX").unwrap();
                    assert!(choices["activeProfile"].is_null());
                    assert_eq!(choices["limitsCdb"], json!(Limits::default()));
                    assert!(!before.on);
                    dev.step().unwrap();
                    if before.output != state(&dev).output || before.gain != state(&dev).gain {
                        assert_eq!(before.levels, [FLOOR; 2]);
                    }
                }
                let s = state(&dev);
                assert_eq!((s.output, s.gain, s.on), (output, gain, false));
                let loud = ceiling(output, gain).min(255 + limits.for_output(output) / 50);
                assert_eq!(s.levels, [loud, 142.min(loud)]);
                assert_eq!(
                    dev.choices(SLOT, "STX").unwrap()["activeProfile"],
                    "Session headphones"
                );
                dev.request(SLOT, "STX", Request::Mute(false)).unwrap();
                finish(&mut dev);
                assert!(state(&dev).on);
                assert_eq!(state(&dev).levels, s.levels);
                switch(&mut dev, 0);
                finish(&mut dev);
                let options = dev.choices(SLOT, "STX").unwrap();
                assert!(options["activeProfile"].is_null());
                assert_eq!(options["effectiveLimitCdb"], limits.speakers);
            }
        }
    }
}

#[test]
fn independent_limits_survive_external_same_card_updates_without_forcing_a_write() {
    let caps = Limits {
        speakers: -4800,
        rear_headphones: -5050,
        front_headphones: -6000,
    };
    let mut dev = device(0, 0, true, [255, 139]);
    dev.request(SLOT, "STX", Request::Limits(caps)).unwrap();
    finish(&mut dev);
    assert_eq!(state(&dev).levels, [159, 139]);
    for (output, label) in OUTPUTS.iter().enumerate() {
        dev.replace_observation(device(output, 0, true, [255, 145]).backend);
        assert_eq!(state(&dev).levels, [255, 145]);
        assert_eq!(dev.choices(SLOT, "STX").unwrap()["limitsCdb"], json!(caps));
        dev.request(SLOT, "STX", Request::Output((*label).into()))
            .unwrap();
        finish(&mut dev);
        let high = 255 + caps.for_output(output) / 50;
        assert_eq!(state(&dev).levels, [high, high.min(145)]);
        let before = state(&dev);
        dev.request(SLOT, "STX", Request::Limits(Limits::default()))
            .unwrap();
        finish(&mut dev);
        assert_eq!(state(&dev), before);
        dev.request(SLOT, "STX", Request::Limits(caps)).unwrap();
        finish(&mut dev);
    }
    let mut other = device(0, 0, true, [255, 255]).backend;
    other.0.devices[0].card.id = "Replacement".into();
    dev.replace_observation(other);
    assert_eq!(
        dev.choices(SLOT, "Replacement").unwrap()["limitsCdb"],
        json!(Limits::default())
    );
}

#[test]
fn rejected_profile_readback_keeps_committed_caps_and_master_muted() {
    let mut dev = device(0, 0, true, [175, 155]);
    let baseline = Limits {
        speakers: -5000,
        rear_headphones: -5000,
        front_headphones: -5000,
    };
    dev.request(SLOT, "STX", Request::Limits(baseline)).unwrap();
    finish(&mut dev);
    dev.request(
        SLOT,
        "STX",
        Request::Profile(profile(2, 2, Limits::default())),
    )
    .unwrap();
    while dev.phase() != Some("Checking final level") {
        dev.step().unwrap();
    }
    let e = read(&dev.backend.0.devices[0]).unwrap().0;
    dev.backend.0.devices[0].controls[e.gain].value = Some(json!([1]));
    assert!(dev.step().is_err());
    assert!(dev.phase().is_none());
    assert!(!state(&dev).on);
    let options = dev.choices(SLOT, "STX").unwrap();
    assert!(options["activeProfile"].is_null());
    assert_eq!(options["limitsCdb"], json!(baseline));
}
