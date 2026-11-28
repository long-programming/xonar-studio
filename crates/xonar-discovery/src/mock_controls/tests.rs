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
