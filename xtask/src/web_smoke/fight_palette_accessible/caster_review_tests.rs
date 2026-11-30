//! Source-producer-shaped runner cases, NOT actual caster/adapter execution.
use super::*;
fn assert_membership(value: &Value, phone: bool) -> Result<(), String> {
    super::assert_membership(value, phone, 390., 844.)
}

// Exact decoded actual row16/20 live pair; ONLY this unit's depleted-control
// envelope is synthetic. It is not a captured disabled rejection or clock run.
fn depleted_actual_pair() -> (Value, Value) {
    let pair: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/caster-real-live-ambient.json"
    ))
    .unwrap();
    let mut baseline = pair["after"].clone();
    baseline["save"]["current_mana"] = json!(0);
    baseline["palette"]["focus"]["focused_is_disabled"] = json!(true);
    baseline["palette"]["focus"]["focused_reason_text"] = json!("Mana insuficientă (nevoie5).");
    let mut live_before = baseline.clone();
    live_before["motion"] = pair["before"]["motion"].clone();
    (live_before, baseline)
}
#[test]
fn caster_review_depleted_capture_brackets_actual_live_ambient_pair_instead_of_weakening_core() {
    let (live_before, stable) = depleted_actual_pair();
    for key in ["owner", "word", "next", "turn", "busy"] {
        assert_eq!(core(&live_before)[key], core(&stable)[key]);
    }
    assert_ne!(
        core(&live_before),
        core(&stable),
        "actual live parallax pair demonstrates old full-core mismatch; not missing final-endpoint cause proof"
    );
    let mut paused = false;
    let mut events = Vec::new();
    let mut trace = Vec::new();
    let result = prove_depleted_capture(&mut trace, false, 1280., 800., |step, trace| {
        events.push(format!("{step:?}"));
        match step {
            DepletedCaptureStep::Clock(value) => {
                paused = value;
                trace.push(json!({"phase":"UNIT-clock-ack-specimen-not-browser","paused":value}));
                Ok(Value::Null)
            }
            DepletedCaptureStep::Before => Ok(if paused {
                stable.clone()
            } else {
                live_before.clone()
            }),
            DepletedCaptureStep::Sample(_) | DepletedCaptureStep::PostPng => Ok(stable.clone()),
            DepletedCaptureStep::Enter => Ok(Value::Null),
        }
    });
    assert!(
        result.is_ok(),
        "old UNPAUSED pair must RED; fix control bracket, never remove ambient fields: {result:?}"
    );
    assert_eq!(events[0], "Clock(true)");
    assert_eq!(events[1], "Before");
    assert_eq!(events[2], "Enter");
    assert_eq!(events.iter().filter(|s| s.starts_with("Sample")).count(), 8);
    assert_eq!(events[11], "PostPng");
    assert_eq!(events.last().unwrap(), "Clock(false)");
    assert!(!paused);
    assert!(trace.iter().any(|r| r["phase"] == "depleted-post-PNG"));
}
#[test]
fn caster_review_depleted_capture_all_drift_is_fatal_recorded_before_gate_with_false_cleanup() {
    let (_, baseline) = depleted_actual_pair();
    for pointer in [
        "/palette/effects/owner_checkpoint",
        "/palette/effects/rng_word_pos",
        "/palette/effects/next_roll",
        "/palette/effects/turn",
        "/palette/effects/presentation_busy",
        "/motion/player_x",
        "/motion/player_staged_x",
        "/motion/enemy_x",
        "/motion/enemy_staged_x",
        "/motion/camera_x",
        "/motion/camera_y",
        "/motion/parallax/0/base_x",
        "/motion/parallax/0/x",
        "/motion/generated_opponent/seed",
    ] {
        let mut bad = baseline.clone();
        let field = bad.pointer_mut(pointer).unwrap();
        *field = match field {
            Value::Bool(b) => json!(!*b),
            Value::Number(n) => json!(n.as_f64().unwrap() + 12345.),
            _ => json!("CHANGED"),
        };
        let mut samples = 0;
        let mut events = Vec::new();
        let mut trace = Vec::new();
        let result = prove_depleted_capture(&mut trace, false, 1280., 800., |step, trace| {
            events.push(format!("{step:?}"));
            match step {
                DepletedCaptureStep::Before => Ok(baseline.clone()),
                DepletedCaptureStep::Sample(_) => {
                    samples += 1;
                    trace.push(json!({"phase":"UNIT-raw-before-decode-specimen","raw_json_before_decode":bad.to_string()}));
                    Ok(if samples == 1 {
                        bad.clone()
                    } else {
                        baseline.clone()
                    })
                }
                DepletedCaptureStep::PostPng => {
                    panic!("must abort at FIRST invalid sample, never later healed sample/PNG")
                }
                _ => Ok(Value::Null),
            }
        });
        assert!(
            result.is_err(),
            "must retain ALL core/motion fields: {pointer}"
        );
        assert_eq!(samples, 1);
        assert_eq!(events.last().unwrap(), "Clock(false)");
        let row = trace
            .iter()
            .find(|r| r["phase"] == "depleted-held-1")
            .expect("invalid FIRST sample retained BEFORE validation");
        assert_eq!(row["observation"], bad);
        assert!(!row["field_differences"].as_array().unwrap().is_empty());
        assert!(
            trace.iter().any(|r| r["phase"] == "depleted-capture-fatal"
                && r["failed_phase"] == "depleted-held-1")
        );
    }
    for pointer in ["/motion/player_x", "/motion/parallax/0/x"] {
        let mut invalid = baseline.clone();
        *invalid.pointer_mut(pointer).unwrap() = Value::Null;
        let mut trace = Vec::new();
        let mut entered = false;
        let mut cleanup = false;
        assert!(
            prove_depleted_capture(&mut trace, false, 1280., 800., |step, _| {
                match step {
                    DepletedCaptureStep::Before => Ok(invalid.clone()),
                    DepletedCaptureStep::Enter => {
                        entered = true;
                        Ok(Value::Null)
                    }
                    DepletedCaptureStep::Clock(false) => {
                        cleanup = true;
                        Ok(Value::Null)
                    }
                    _ => Ok(Value::Null),
                }
            })
            .is_err()
        );
        assert!(
            !entered && cleanup,
            "nonfinite/missing baseline fatal before input, false cleanup required"
        );
    }
}

#[test]
fn caster_review_depleted_after_ack_baseline_and_false_cleanup_fail_closed() {
    let (_, baseline) = depleted_actual_pair();
    for (pointer, value) in [
        ("/palette/effects/presentation_busy", json!(true)),
        ("/palette/effects/turn", json!(ENEMY)),
        ("/palette/focus/focused_is_disabled", json!(false)),
        (
            "/palette/focus/focused_reason_text",
            json!("Așteaptă acțiunea precedentă"),
        ),
        ("/palette/focus/focused_id", json!("quick-strike")),
        ("/save/current_mana", json!(3)),
    ] {
        let mut bad = baseline.clone();
        *bad.pointer_mut(pointer).unwrap() = value;
        let mut trace = Vec::new();
        let mut entered = false;
        let mut events = Vec::new();
        let result = prove_depleted_capture(&mut trace, false, 1280., 800., |step, _| {
            events.push(format!("{step:?}"));
            match step {
                DepletedCaptureStep::Before => Ok(bad.clone()),
                DepletedCaptureStep::Enter => {
                    entered = true;
                    Ok(Value::Null)
                }
                _ => Ok(Value::Null),
            }
        });
        assert!(
            result.is_err() && !entered,
            "bad AFTER-ACK baseline must fail BEFORE input:{pointer}"
        );
        assert_eq!(events[0], "Clock(true)");
        assert_eq!(events.last().unwrap(), "Clock(false)");
        assert!(
            trace
                .iter()
                .any(|r| r["phase"] == "depleted-before-validation" && r["observation"] == bad)
        );
    }
    let mut post_bad = baseline.clone();
    post_bad["motion"]["camera_x"] = json!(99);
    let mut post_trace = Vec::new();
    let mut post_events = Vec::new();
    let post_result = prove_depleted_capture(&mut post_trace, false, 1280., 800., |step, _| {
        post_events.push(format!("{step:?}"));
        match step {
            DepletedCaptureStep::Before | DepletedCaptureStep::Sample(_) => Ok(baseline.clone()),
            DepletedCaptureStep::PostPng => Ok(post_bad.clone()),
            _ => Ok(Value::Null),
        }
    });
    assert!(post_result.is_err());
    assert_eq!(post_events.last().unwrap(), "Clock(false)");
    assert_eq!(
        post_events
            .iter()
            .filter(|s| s.starts_with("Sample"))
            .count(),
        8
    );
    assert!(
        post_trace
            .iter()
            .any(|r| r["phase"] == "depleted-post-PNG" && r["observation"] == post_bad)
    );
    assert!(
        post_trace
            .iter()
            .any(|r| r["failed_phase"] == "depleted-post-PNG")
    );
    let mut trace = Vec::new();
    let result = prove_depleted_capture(&mut trace, false, 1280., 800., |step, _| match step {
        DepletedCaptureStep::Before
        | DepletedCaptureStep::Sample(_)
        | DepletedCaptureStep::PostPng => Ok(baseline.clone()),
        DepletedCaptureStep::Clock(false) => Err("UNIT false ack failed".into()),
        _ => Ok(Value::Null),
    });
    assert!(result.is_err());
    assert!(
        trace
            .iter()
            .any(|r| r["failed_phase"] == "depleted-clock-false-cleanup")
    );
}

#[test]
fn caster_review_actual_dom_node_schema_is_fail_closed_before_unsupported() {
    let lock = include_str!("../../../../Cargo.lock");
    let cargo = include_str!("../../../../Cargo.toml");
    let html = include_str!("../../../../index.html");
    let check = |nodes: Value| {
        classify_actual_probe(
            Ok(&json!({"url":"http://actual-page/","nodes":nodes}).to_string()),
            lock,
            cargo,
            html,
            WEB_TARGET,
        )
        .status
    };
    assert_eq!(
        check(json!([null])),
        ActualA11yStatus::Error,
        "EXACT reviewer counterexample must ERROR, not UnsupportedPlatform"
    );
    let loader = json!({"tag":"DIV","role":"progressbar","name":"Se încarcă","readonly":null,"description":null,"text":""});
    assert_eq!(check(json!([])), ActualA11yStatus::UnsupportedPlatform);
    assert_eq!(
        check(json!([loader.clone()])),
        ActualA11yStatus::UnsupportedPlatform
    );
    let mut nullable = loader.clone();
    for key in ["role", "name", "readonly", "description"] {
        nullable[key] = Value::Null;
    }
    assert_eq!(
        check(json!([nullable])),
        ActualA11yStatus::UnsupportedPlatform,
        "present null attributes are legal actual getAttribute results"
    );
    for node in [json!(false), json!(17), json!("bad"), json!([])] {
        assert_eq!(check(json!([node])), ActualA11yStatus::Error);
    }
    for key in ["tag", "role", "name", "readonly", "description", "text"] {
        let mut missing = loader.clone();
        missing.as_object_mut().unwrap().remove(key);
        assert_eq!(
            check(json!([missing])),
            ActualA11yStatus::Error,
            "missing {key}"
        );
        for value in [json!(19), json!({}), json!([]), json!(true)] {
            let mut malformed = loader.clone();
            malformed[key] = value;
            assert_eq!(
                check(json!([malformed])),
                ActualA11yStatus::Error,
                "wrong type {key}"
            );
        }
    }
    for key in ["tag", "text"] {
        let mut null = loader.clone();
        null[key] = Value::Null;
        assert_eq!(
            check(json!([null])),
            ActualA11yStatus::Error,
            "required string cannot be null: {key}"
        );
    }
}

fn phone() -> Value {
    // Field names/semantics copied from the EXISTING PhonePaletteSnapshot
    // publisher. Synthetic caster geometry: six48x56 categories + one44px
    // action inside the existing full-window phone bar, outside the stage.
    let mut targets = Vec::new();
    for index in 0..6 {
        targets.push(json!({"x":12+index*60,"y":760,"width":48,"height":56}));
    }
    targets.push(json!({"x":12,"y":710,"width":100,"height":44}));
    json!({"palette":{"button_count":1,"fits":false,"focus":{"focused_id":CAST,"focused_is_category":false},"effects":{"layout":{"palette":{"x":0,"y":700,"width":390,"height":144},"window":{"x":0,"y":0,"width":390,"height":844},"panels":[{"side":"Player","rect":{"x":0,"y":300,"width":180,"height":60}},{"side":"Enemy","rect":{"x":200,"y":300,"width":180,"height":60}}],"fighters":[{"x":80,"y":400,"width":60,"height":100},{"x":250,"y":400,"width":60,"height":100}],"logs":[{"x":36,"y":173,"width":318,"height":89}]}},"phone":{"visible_category_count":6,"open_category":"spells","open_action_ids":[CAST],"targets":targets,"fits_in_window":true,"min_target_size":44,"overlaps_status_panels":false,"overlaps_fighter_region":false,"overlaps_log_panel":false}}})
}
#[test]
fn caster_review_phone_window_not_stage_and_exact_membership_contract() {
    let valid = phone();
    assert_membership(&valid, true).expect("intended phone stage-false/window-true MUST pass");
    for key in [
        "fits_in_window",
        "overlaps_log_panel",
        "overlaps_status_panels",
        "overlaps_fighter_region",
    ] {
        let mut bad = valid.clone();
        bad["palette"]["phone"][key] = json!(key != "fits_in_window");
        assert!(assert_membership(&bad, true).is_err(), "{key}");
    }
    for (field, value) in [
        ("open_action_ids", json!([])),
        ("visible_category_count", json!(5)),
        ("min_target_size", json!(43)),
    ] {
        let mut bad = valid.clone();
        bad["palette"]["phone"][field] = value;
        assert!(assert_membership(&bad, true).is_err(), "{field}");
    }
    let mut clipped = valid.clone();
    clipped["palette"]["phone"]["targets"][0]["x"] = json!(-1);
    assert!(assert_membership(&clipped, true).is_err());
    let mut collision = valid.clone();
    collision["palette"]["effects"]["layout"]["logs"][0] =
        collision["palette"]["phone"]["targets"][0].clone();
    assert!(
        assert_membership(&collision, true).is_err(),
        "actual overlap fails even if published flag is false"
    );
    let mut desktop = valid;
    desktop["palette"]["button_count"] = json!(11);
    assert!(
        assert_membership(&desktop, false).is_err(),
        "never waive desktop stage fit"
    );
    desktop["palette"]["fits"] = json!(true);
    assert!(assert_membership(&desktop, false).is_ok());
}
fn motion_before() -> Value {
    // Exact motion subtree from retained REAL170 browser before observation;
    // provenance file identifies it. Core envelope is synthetic first-Cast.
    let motion: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/caster-real-motion.json"
    ))
    .unwrap();
    json!({"motion":motion,"palette":{"effects":{"turn":PLAYER,"presentation_busy":false,"rng_word_pos":"2","next_roll":11,"owner_checkpoint":"unchanged-empty"}}})
}
fn first(before: &Value) -> Value {
    let mut after = before.clone();
    after["palette"]["effects"]["turn"] = json!(ENEMY);
    after["palette"]["effects"]["presentation_busy"] = json!(true);
    after
}
#[test]
fn caster_review_invalid_first_is_recorded_and_fatal_without_reading_healed_candidate() {
    let before = motion_before();
    let valid = first(&before);
    let mut invalid = valid.clone();
    invalid["motion"]["player_x"] = json!(42);
    let mut candidates = std::collections::VecDeque::from([invalid.clone(), valid]);
    let mut trace = Vec::new();
    let mut calls = 0;
    let result = acquire_first_cast(&before, &mut trace, |_frame, _trace| {
        calls += 1;
        Ok(candidates.pop_front().unwrap())
    });
    assert!(result.is_err());
    assert_eq!(
        calls, 1,
        "FIRST error must abort immediately, no healed-frame search"
    );
    assert_eq!(candidates.len(), 1);
    let observed = trace
        .iter()
        .find(|row| row["phase"] == "FIRST-Cast-observed-before-validation")
        .expect("invalid FIRST decoded evidence must exist despite fatal Err");
    assert_eq!(observed["frame"], 0);
    assert_eq!(observed["observation"], invalid);
    assert!(
        !trace
            .iter()
            .any(|row| row["phase"] == "FIRST-real-cast-held-no-RNG"),
        "invalid endpoint never labeled accepted/passed"
    );
}

#[test]
fn caster_review_motion_first_held_and_capture_require_actual_staged_finite_unchanged() {
    let before = motion_before();
    let valid = first(&before);
    assert!(validate_first_cast(&before, &valid).is_ok());
    for field in [
        "player_x",
        "enemy_x",
        "player_staged_x",
        "enemy_staged_x",
        "camera_x",
        "camera_y",
    ] {
        let mut bad = valid.clone();
        bad["motion"][field] = json!(333);
        assert!(
            validate_first_cast(&before, &bad).is_err(),
            "FIRST/held/postcapture {field}"
        );
        bad["motion"][field] = Value::Null;
        assert!(
            validate_first_cast(&before, &bad).is_err(),
            "nonfinite wire null {field}"
        );
    }
    let mut missing = valid.clone();
    missing.as_object_mut().unwrap().remove("motion");
    assert!(validate_first_cast(&before, &missing).is_err());
    let mut parallax = valid;
    parallax["motion"]["parallax"][0]["x"] = json!(1);
    assert!(validate_first_cast(&before, &parallax).is_err());
    assert!(
        OBSERVATION_SCRIPT.contains("rff_review_motion_v1"),
        "actual existing query must read motion"
    );
}
fn ax_phone() -> Value {
    // ACTUAL CDP Accessibility.getFullAXTree wire SHAPE; manual semantic test
    // specimen only. No locked WASM adapter can produce this tree today.
    json!({"nodes":[{"nodeId":"spell","role":{"value":"button"},"name":{"value":"Descântec de foc"}},{"nodeId":"log","role":{"value":"log"},"name":{"value":"Jurnalul luptei"},"description":{"value":"Jurnal numai pentru citire. PageUp și PageDown derulează; Home la început, End la final. Tab iese din jurnal."},"properties":[{"name":"readonly","value":{"value":true}}],"childIds":["text"]},{"nodeId":"text","role":{"value":"StaticText"},"name":{"value":"Trei mesaje originale Șț ffi é"}},{"nodeId":"category","role":{"value":"button"},"name":{"value":"Vrăji"}}]})
}
#[test]
fn caster_review_actual_supported_surface_never_accepts_empty_unrelated_or_wrong_log() {
    assert!(validate_supported_ax(&json!({"nodes":[]}), true).is_err());
    assert!(
        validate_supported_ax(
            &json!({"nodes":[{"role":{"value":"progressbar"},"name":{"value":"Se încarcă"}}]}),
            true
        )
        .is_err()
    );
    let valid = ax_phone();
    assert!(validate_supported_ax(&valid, true).is_ok());
    for field in ["role", "name", "description", "properties"] {
        let mut bad = valid.clone();
        bad["nodes"][1][field] = Value::Null;
        assert!(validate_supported_ax(&bad, true).is_err(), "{field}");
    }
    let mut duplicate = valid.clone();
    duplicate["nodes"][1]["childIds"] = json!(["text", "text2"]);
    let mut text = duplicate["nodes"][2].clone();
    text["nodeId"] = json!("text2");
    duplicate["nodes"].as_array_mut().unwrap().push(text);
    assert!(validate_supported_ax(&duplicate, true).is_err());
    let mut desktop = valid;
    desktop["nodes"].as_array_mut().unwrap().truncate(1);
    assert!(validate_supported_ax(&desktop, false).is_ok());
    assert!(validate_supported_ax(&desktop, true).is_err());
    let mut missing_spell = ax_phone();
    missing_spell["nodes"].as_array_mut().unwrap().remove(0);
    assert!(validate_supported_ax(&missing_spell, true).is_err());
    let mut wrong_role = ax_phone();
    wrong_role["nodes"][1]["role"]["value"] = json!("button");
    assert!(validate_supported_ax(&wrong_role, true).is_err());
    let mut writable = ax_phone();
    writable["nodes"][1]["properties"][0]["value"]["value"] = json!(false);
    assert!(validate_supported_ax(&writable, true).is_err());
}

#[test]
fn caster_review_actual_capability_exact_locked_configuration_only_never_empty_tree_pass() {
    let lock = include_str!("../../../../Cargo.lock");
    let cargo = include_str!("../../../../Cargo.toml");
    let html = include_str!("../../../../index.html");
    for nodes in [
        json!([]),
        json!([{"tag":"DIV","role":"progressbar","name":"Se încarcă","readonly":null,"description":null,"text":""}]),
    ] {
        let raw = json!({"url":"http://actual-page/","nodes":nodes}).to_string();
        let report = classify_actual_probe(Ok(&raw), lock, cargo, html, WEB_TARGET);
        assert_eq!(report.status, ActualA11yStatus::UnsupportedPlatform);
        assert!(report.reason.contains("null.rs"));
        assert!(report.follow_up.ends_with("/428"));
        let encoded = serde_json::to_value(&report).unwrap();
        assert_eq!(encoded["status"], "unsupported-platform");
        assert_eq!(encoded["target"], WEB_TARGET);
        assert_eq!(encoded["configuration"]["cargo_lock_blake3"], LOCK_HASH);
        assert!(
            validate_supported_ax(&serde_json::from_str::<Value>(&raw).unwrap(), true).is_err(),
            "unrelated/empty actual data NEVER semantic PASS"
        );
    }
    let raw = json!({"url":"http://actual-page/","nodes":[]}).to_string();
    for (l, c, h, t) in [
        (
            format!("{lock}\n"),
            cargo.to_owned(),
            html.to_owned(),
            WEB_TARGET,
        ),
        (
            lock.to_owned(),
            format!("{cargo}\n"),
            html.to_owned(),
            WEB_TARGET,
        ),
        (
            lock.to_owned(),
            cargo.to_owned(),
            format!("{html}\n"),
            WEB_TARGET,
        ),
        (
            lock.to_owned(),
            cargo.to_owned(),
            html.to_owned(),
            "wasm32-wasip1",
        ),
    ] {
        assert_eq!(
            classify_actual_probe(Ok(&raw), &l, &c, &h, t).status,
            ActualA11yStatus::Error
        );
    }
    for bad in ["not-json", "{}", "null"] {
        assert_eq!(
            classify_actual_probe(Ok(bad), lock, cargo, html, WEB_TARGET).status,
            ActualA11yStatus::Error
        );
    }
    assert_eq!(
        classify_actual_probe(
            Err("actual query failure".into()),
            lock,
            cargo,
            html,
            WEB_TARGET
        )
        .status,
        ActualA11yStatus::Error,
        "probe error cannot become unsupported fallback"
    );
}
