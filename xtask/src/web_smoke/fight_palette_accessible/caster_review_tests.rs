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

// Actual f4 published stale READY(word5/log66) -> BUSY(word8/log174).
// Enclosing unit envelope and later READY continuation are SYNTHETIC, not browser proof.
#[test]
fn caster_review_rest_causal_actual_stale_ready_must_not_release_queued_focus() {
    for phone in [false, true] {
        let mut values = if phone {
            rest_tail_values()
        } else {
            rest_desktop_values()
        };
        values.1["palette"]["effects"]["rng_word_pos"] = json!("5");
        values.1["palette"]["effects"]["next_roll"] = json!(11);
        values.1["palette"]["effects"]["layout"]["logs"][0]["height"] = json!(66);
        let mut polls = 0;
        let mut inputs = 0;
        let mut focuses = 0;
        let mut trace = Vec::new();
        let (w, h) = if phone { (390., 844.) } else { (1280., 800.) };
        let result = prove_rest_tail(&mut trace, phone, w, h, |step, _| {
            match step {
                RestTailStep::Enter => inputs += 1,
                RestTailStep::Reply => {
                    polls += 1;
                    let mut v = values.1.clone();
                    if polls >= 2 {
                        v["palette"]["effects"]["rng_word_pos"] = json!("8");
                        v["palette"]["effects"]["next_roll"] = json!(86);
                        v["palette"]["effects"]["layout"]["logs"][0]["height"] = json!(174);
                    }
                    if polls == 2 {
                        v["palette"]["effects"]["presentation_busy"] = json!(true);
                        v["palette"]["focus"]["focused_is_disabled"] = json!(true);
                        v["palette"]["focus"]["focused_reason_text"] =
                            json!("Se așteaptă finalizarea acțiunii precedente.");
                    }
                    return Ok(v);
                }
                RestTailStep::FocusCast => {
                    focuses += 1;
                    if polls < 3 {
                        return Err(
                            "UNIT premature Cast focus while queued Rest not positively completed"
                                .into(),
                        );
                    }
                }
                _ => {}
            }
            Ok(rest_specimen(step, &values))
        });
        assert!(
            result.is_ok(),
            "actual stale READY must remain pending: {result:?}"
        );
        assert_eq!((inputs, focuses, polls), (1, 1, 3));
    }
}

#[test]
fn caster_review_rest_causal_unchanged_pending_and_next_preview_never_witness_or_refocus() {
    for phone in [false, true] {
        let values = if phone {
            rest_tail_values()
        } else {
            rest_desktop_values()
        };
        let mut polls = 0;
        let mut inputs = 0;
        let mut focuses = 0;
        let mut trace = Vec::new();
        let (w, h) = if phone { (390., 844.) } else { (1280., 800.) };
        let result = prove_rest_tail(&mut trace, phone, w, h, |step, _| {
            match step {
                RestTailStep::Enter => inputs += 1,
                RestTailStep::FocusCast => focuses += 1,
                RestTailStep::Clock(true) => panic!("never pause an unconsumed/pending input"),
                RestTailStep::Reply => {
                    polls += 1;
                    let mut v = values.1.clone();
                    // Preview inequality is NOT the actual word-position witness.
                    v["palette"]["effects"]["next_roll"] = json!(polls % 100);
                    return Ok(v);
                }
                _ => {}
            }
            Ok(rest_specimen(step, &values))
        });
        assert!(result.unwrap_err().contains("1200"));
        assert_eq!((inputs, focuses, polls), (1, 0, 1200));
        assert!(
            !trace
                .iter()
                .any(|r| r["phase"] == "rest-FIRST-positive-causal-witness")
        );
        assert_eq!(trace.last().unwrap()["failed_step"], "Reply");
    }
}

#[test]
fn caster_review_rest_causal_post_focus_busy_is_live_same_budget_focus_once() {
    for phone in [false, true] {
        let values = if phone {
            rest_tail_values()
        } else {
            rest_desktop_values()
        };
        let (mut polls, mut inputs, mut focuses) = (0, 0, 0);
        let (w, h) = if phone { (390., 844.) } else { (1280., 800.) };
        let mut trace = Vec::new();
        prove_rest_tail(&mut trace, phone, w, h, |step, _| {
            match step {
                RestTailStep::Enter => inputs += 1,
                RestTailStep::Reply => {
                    polls += 1;
                    if polls > 1 {
                        let mut v = values.2.clone();
                        if polls < 4 {
                            v["palette"]["effects"]["presentation_busy"] = json!(true);
                            v["palette"]["focus"]["focused_is_disabled"] = json!(true);
                            v["palette"]["focus"]["focused_reason_text"] =
                                json!("Se așteaptă finalizarea acțiunii precedente.");
                        }
                        return Ok(v);
                    }
                }
                RestTailStep::FocusCast => {
                    focuses += 1;
                    let mut v = values.2.clone();
                    v["palette"]["effects"]["presentation_busy"] = json!(true);
                    v["palette"]["focus"]["focused_is_disabled"] = json!(true);
                    v["palette"]["focus"]["focused_reason_text"] =
                        json!("Se așteaptă finalizarea acțiunii precedente.");
                    return Ok(v);
                }
                RestTailStep::Clock(true) => assert_eq!((inputs, focuses, polls), (1, 1, 4)),
                _ => {}
            }
            Ok(rest_specimen(step, &values))
        })
        .unwrap();
        let counters: Vec<_> = trace
            .iter()
            .filter(|r| r["phase"] == "rest-live-budget")
            .map(|r| r["natural_polls"].as_u64().unwrap())
            .collect();
        assert!(counters.windows(2).all(|p| p[0] <= p[1]));
        assert_eq!(counters.last(), Some(&4));
        assert_eq!(
            trace
                .iter()
                .filter(|r| r["phase"] == "rest-FIRST-positive-causal-witness")
                .count(),
            1
        );
    }
}

#[test]
fn caster_review_rest_causal_post_focus_busy_exhausts_total_budget_not_a_second_window() {
    let values = rest_tail_values();
    let mut trace = Vec::new();
    let (mut polls, mut inputs, mut focuses) = (0, 0, 0);
    let result = prove_rest_tail(&mut trace, true, 390., 844., |step, _| {
        let mut v = rest_specimen(step, &values);
        match step {
            RestTailStep::Enter => inputs += 1,
            RestTailStep::FocusCast => focuses += 1,
            RestTailStep::Reply => polls += 1,
            RestTailStep::Clock(true) => panic!("cannot pause incomplete presentation"),
            _ => {}
        }
        if step == RestTailStep::FocusCast || (step == RestTailStep::Reply && polls > 1) {
            v = values.2.clone();
            v["palette"]["effects"]["presentation_busy"] = json!(true);
            v["palette"]["focus"]["focused_is_disabled"] = json!(true);
            v["palette"]["focus"]["focused_reason_text"] =
                json!("Se așteaptă finalizarea acțiunii precedente.");
        }
        Ok(v)
    });
    assert!(result.unwrap_err().contains("1200"));
    assert_eq!((inputs, focuses, polls), (1, 1, 1200));
    assert_eq!(trace.last().unwrap()["failed_step"], "Reply");
}

#[test]
fn caster_review_rest_causal_transient_witness_does_not_require_rng_advance() {
    let mut values = rest_tail_values();
    values.2["palette"]["effects"]["rng_word_pos"] =
        values.1["palette"]["effects"]["rng_word_pos"].clone();
    values.3["palette"]["effects"]["rng_word_pos"] =
        values.1["palette"]["effects"]["rng_word_pos"].clone();
    let mut polls = 0;
    let mut trace = Vec::new();
    prove_rest_tail(&mut trace, true, 390., 844., |step, _| {
        let mut v = rest_specimen(step, &values);
        if step == RestTailStep::Reply {
            polls += 1;
            if polls == 1 {
                v["palette"]["effects"]["turn"] = json!(ENEMY);
                v["palette"]["effects"]["presentation_busy"] = json!(true);
            }
        }
        Ok(v)
    })
    .unwrap();
    assert_eq!(polls, 2);
    let witness = trace
        .iter()
        .find(|r| r["phase"] == "rest-FIRST-positive-causal-witness")
        .unwrap();
    assert_eq!(witness["source"], "observed-Enemy-or-busy");
}

#[test]
fn caster_review_rest_causal_scope_boss_unknown_and_malformed_word_fail_closed() {
    let mut cases = vec![
        ("/save/lap", json!(2)),
        ("/save/ladder_progress", json!(4)), // actual first-lap Muma Pădurii boss/intro hold
        ("/save/ladder_progress", Value::Null),
        ("/save/seeded_opponent", json!({"encounter_id":"unknown"})),
        ("/motion/generated_opponent", json!({"seed":0})),
    ];
    for word in [
        Value::Null,
        json!(5),
        json!(""),
        json!("+5"),
        json!(" 5"),
        json!("NaN"),
        json!("340282366920938463463374607431768211456"),
    ] {
        cases.push(("/palette/effects/rng_word_pos", word));
    }
    for (path, bad) in cases {
        let mut values = rest_tail_values();
        for v in [&mut values.0, &mut values.1, &mut values.2, &mut values.3] {
            *v.pointer_mut(path).expect(path) = bad.clone();
        }
        let mut steps = Vec::new();
        let mut trace = Vec::new();
        let result = prove_rest_tail(&mut trace, true, 390., 844., |step, _| {
            steps.push(step);
            Ok(rest_specimen(step, &values))
        });
        assert!(result.is_err(), "unknown scope/counter {path} {bad}");
        assert!(!steps.contains(&RestTailStep::Enter));
        assert_eq!(steps.last(), Some(&RestTailStep::Clock(false)));
    }
}

#[test]
fn caster_review_rest_causal_invalid_live_evidence_never_heals_even_when_busy() {
    for phone in [false, true] {
        let values = if phone {
            rest_tail_values()
        } else {
            rest_desktop_values()
        };
        let (w, h) = if phone { (390., 844.) } else { (1280., 800.) };
        for (path, bad) in [
            ("/screen", json!("Unknown")),
            ("/screen", json!("GameOver")),
            ("/save/current_mana", json!(10)),
            ("/motion/player_x", Value::Null),
            ("/motion/generated_opponent", json!({"seed":0})),
            ("/palette/effects/layout/mobile", json!(!phone)),
            ("/palette/effects/rng_word_pos", json!("bad")),
            ("/palette/effects/rng_word_pos", json!("0")), // backward/reseeded
            ("/palette/effects/presentation_busy", Value::Null),
            ("/palette/effects/next_roll", json!(100)),
            ("/palette/effects/turn", json!("unknown")),
            ("/palette/effects/owner_checkpoint", json!("")),
            ("/palette/focus/focused_id", json!(CAST)),
            ("/palette/focus/focus_marker_visible", json!(false)),
            ("/a11y/focused_entity", Value::Null),
            ("/a11y/focused_rect/width", json!(43)),
            ("/palette/effects/layout/window/height", json!(0)),
        ] {
            let mut polls = 0;
            let mut trace = Vec::new();
            let result = prove_rest_tail(&mut trace, phone, w, h, |step, _| {
                let mut v = rest_specimen(step, &values);
                if step == RestTailStep::Reply {
                    polls += 1;
                    if polls == 1 {
                        v["palette"]["effects"]["presentation_busy"] = json!(true);
                        *v.pointer_mut(path).expect(path) = bad.clone();
                    }
                }
                Ok(v)
            });
            assert!(
                result.is_err(),
                "must reject FIRST invalid live {path} {bad}"
            );
            assert_eq!(polls, 1, "no later healed sample");
        }
    }
    // Focus helper may observe legal busy, never wrong focus/geometry hidden by busy.
    let values = rest_tail_values();
    let mut trace = Vec::new();
    let mut polls = 0;
    assert!(
        prove_rest_tail(&mut trace, true, 390., 844., |step, _| {
            let mut v = rest_specimen(step, &values);
            if step == RestTailStep::Reply {
                polls += 1;
            }
            if step == RestTailStep::FocusCast {
                v["palette"]["effects"]["presentation_busy"] = json!(true);
                v["palette"]["focus"]["focused_id"] = json!("rest");
            }
            Ok(v)
        })
        .is_err()
    );
    assert_eq!(polls, 1);
}

#[test]
fn caster_review_rest_causal_elapsed_and_poll_budget_never_reset_or_grant_grace() {
    let mut trace = Vec::new();
    assert!(
        rest_live_budget(
            Instant::now() - Duration::from_secs(31),
            0,
            &mut trace,
            "UNIT expired before input work"
        )
        .is_err()
    );
    assert!(rest_live_budget(Instant::now(), 1200, &mut trace, "UNIT last existing poll").is_ok());
    assert!(
        rest_live_budget(
            Instant::now(),
            1201,
            &mut trace,
            "UNIT forbidden extra poll"
        )
        .is_err()
    );
    assert_eq!(trace[0]["max_elapsed_seconds"], 30);
    assert_eq!(trace[2]["natural_polls"], 1201);
}

// Reviewer static counterexample, NOT an observed CI event or browser execution.
#[test]
fn caster_review_rest_reason_ready_disabled_unknown_cannot_release_healthy_cast() {
    let mut values = rest_tail_values();
    values.1["palette"]["effects"]["rng_word_pos"] = json!("5");
    let mut offending = values.1.clone();
    offending["palette"]["effects"]["rng_word_pos"] = json!("8");
    offending["palette"]["focus"]["focused_is_disabled"] = json!(true);
    offending["palette"]["focus"]["focused_reason_text"] = json!("UNKNOWN");
    let mut steps = Vec::new();
    let mut trace = Vec::new();
    let result = prove_rest_tail(&mut trace, true, 390., 844., |step, trace| {
        steps.push(step);
        if step == RestTailStep::Reply {
            let raw = offending.to_string();
            trace.push(json!({"phase":"UNIT review-counterexample-raw-before-decode","raw_json_before_decode":raw}));
            return serde_json::from_str(&raw).map_err(|e| e.to_string());
        }
        // Healthy affordable Cast continuation is deliberately AVAILABLE.
        Ok(rest_specimen(step, &values))
    });
    assert!(
        result.is_err(),
        "READY disabled UNKNOWN Rest incorrectly PASSED/released focus: {steps:?}"
    );
    assert_eq!(
        steps.iter().filter(|s| **s == RestTailStep::Enter).count(),
        1
    );
    assert_eq!(
        steps.iter().filter(|s| **s == RestTailStep::Reply).count(),
        1
    );
    assert!(
        !steps.contains(&RestTailStep::FocusCast),
        "healthy Cast must remain UNREAD"
    );
    assert!(!steps.contains(&RestTailStep::Clock(true)));
    assert!(!steps.contains(&RestTailStep::RecoveredPng));
    assert_eq!(steps.last(), Some(&RestTailStep::Clock(false)));
    let raw = trace
        .iter()
        .find(|r| r["phase"] == "UNIT review-counterexample-raw-before-decode")
        .unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(raw["raw_json_before_decode"].as_str().unwrap()).unwrap(),
        offending
    );
    assert!(
        trace
            .iter()
            .any(|r| r["phase"] == "rest-live-before-validation" && r["observation"] == offending)
    );
    assert!(
        !trace
            .iter()
            .any(|r| r["phase"] == "rest-FIRST-positive-causal-witness")
    );
}

#[test]
fn caster_review_rest_reason_unknown_or_malformed_disabled_always_fatal_before_witness() {
    // Static reviewer counterexamples in synthetic envelopes, NOT actual CI.
    for phone in [false, true] {
        for active in [false, true] {
            for cleanup_fails in [false, true] {
                for reason in [
                    json!("UNKNOWN"),
                    json!("Mana insuficientă"),
                    Value::Null,
                    json!(5),
                    json!({"reason":"UNKNOWN"}),
                    json!([]),
                ] {
                    let mut values = if phone {
                        rest_tail_values()
                    } else {
                        rest_desktop_values()
                    };
                    values.1["palette"]["effects"]["rng_word_pos"] = json!("5");
                    let mut bad = values.1.clone();
                    bad["palette"]["effects"]["rng_word_pos"] = json!("8");
                    bad["palette"]["focus"]["focused_is_disabled"] = json!(true);
                    // [] selects missing key rather than only JSON null.
                    if reason == json!([]) {
                        bad["palette"]["focus"]
                            .as_object_mut()
                            .unwrap()
                            .remove("focused_reason_text");
                    } else {
                        bad["palette"]["focus"]["focused_reason_text"] = reason;
                    }
                    if active {
                        bad["palette"]["effects"]["turn"] = json!(ENEMY);
                        bad["palette"]["effects"]["presentation_busy"] = json!(true);
                    }
                    let (w, h) = if phone { (390., 844.) } else { (1280., 800.) };
                    let mut steps = Vec::new();
                    let mut trace = Vec::new();
                    let mut false_acks = 0;
                    let result = prove_rest_tail(&mut trace, phone, w, h, |step, trace| {
                        steps.push(step);
                        if step == RestTailStep::Clock(false) {
                            false_acks += 1;
                            if cleanup_fails && false_acks == 2 {
                                return Err("UNIT false cleanup ACK failed".into());
                            }
                        }
                        if step == RestTailStep::Reply {
                            let raw = bad.to_string();
                            trace.push(json!({"phase":"UNIT disabled-reason-raw-before-decode","raw_json_before_decode":raw}));
                            return serde_json::from_str(&raw).map_err(|e| e.to_string());
                        }
                        // Healthy future is AVAILABLE but must remain UNREAD.
                        Ok(rest_specimen(step, &values))
                    });
                    let error = result.unwrap_err();
                    assert_eq!(error.contains("false cleanup ALSO failed"), cleanup_fails);
                    assert_eq!(
                        false_acks, 2,
                        "mandatory false cleanup attempted even after offending sample"
                    );
                    for step in [RestTailStep::Enter, RestTailStep::Reply] {
                        assert_eq!(steps.iter().filter(|s| **s == step).count(), 1);
                    }
                    assert!(!steps.contains(&RestTailStep::FocusCast));
                    assert!(!steps.contains(&RestTailStep::Clock(true)));
                    assert!(!steps.contains(&RestTailStep::RecoveredPng));
                    assert_eq!(steps.last(), Some(&RestTailStep::Clock(false)));
                    assert!(
                        !trace
                            .iter()
                            .any(|r| r["phase"] == "rest-FIRST-positive-causal-witness")
                    );
                    assert!(
                        trace
                            .iter()
                            .any(|r| r["phase"] == "rest-live-before-validation"
                                && r["observation"] == bad)
                    );
                    let raw = trace
                        .iter()
                        .find(|r| r["phase"] == "UNIT disabled-reason-raw-before-decode")
                        .unwrap();
                    assert_eq!(
                        serde_json::from_str::<Value>(
                            raw["raw_json_before_decode"].as_str().unwrap()
                        )
                        .unwrap(),
                        bad
                    );
                }
            }
        }
    }
}

#[test]
fn caster_review_rest_reason_known_publication_lag_and_enabled_cost_or_null_stay_valid() {
    for phone in [false, true] {
        for (disabled, reason) in [
            (true, json!("Se așteaptă finalizarea acțiunii precedente.")),
            (true, json!("Nu e rândul tău.")),
            (false, json!("+20 stamina · +10 mana")),
            (false, Value::Null),
        ] {
            let values = if phone {
                rest_tail_values()
            } else {
                rest_desktop_values()
            };
            let (w, h) = if phone { (390., 844.) } else { (1280., 800.) };
            let mut steps = Vec::new();
            prove_rest_tail(&mut Vec::new(), phone, w, h, |step, _| {
                steps.push(step);
                let mut v = rest_specimen(step, &values);
                if step == RestTailStep::Reply {
                    v["palette"]["focus"]["focused_is_disabled"] = json!(disabled);
                    v["palette"]["focus"]["focused_reason_text"] = reason.clone();
                }
                Ok(v)
            })
            .unwrap();
            assert_eq!(
                steps
                    .iter()
                    .filter(|s| **s == RestTailStep::FocusCast)
                    .count(),
                1
            );
            assert_eq!(
                steps.iter().filter(|s| **s == RestTailStep::Enter).count(),
                1
            );
        }
    }
}

// Synthetic tail protocol only; NOT real Rest, numeric pool or browser scroll proof.
fn rest_tail_values() -> (Value, Value, Value, Value) {
    let (_, mut depleted) = depleted_actual_pair();
    let shape = phone();
    depleted["palette"]["button_count"] = shape["palette"]["button_count"].clone();
    depleted["palette"]["phone"] = shape["palette"]["phone"].clone();
    depleted["palette"]["effects"]["layout"] = shape["palette"]["effects"]["layout"].clone();
    depleted["save"]["lap"] = json!(1);
    depleted["save"]["ladder_progress"] = json!(2);
    depleted["save"]["seeded_opponent"] = Value::Null;
    depleted["motion"]["generated_opponent"] = Value::Null;
    depleted["palette"]["effects"]["layout"]["mobile"] = json!(true);
    depleted["palette"]["effects"]["layout"]["stage"] =
        json!({"x":0,"y":0,"width":390,"height":700});
    depleted["a11y"]["focused_rect"] = shape["palette"]["phone"]["targets"][6].clone();
    depleted["a11y"]["targets"] = shape["palette"]["phone"]["targets"].clone();
    let mut rest = depleted.clone();
    rest["palette"]["focus"]["focused_id"] = json!("rest");
    rest["palette"]["focus"]["focused_is_disabled"] = json!(false);
    rest["palette"]["phone"]["open_category"] = json!("utility");
    rest["palette"]["phone"]["open_action_ids"] = json!(["rest"]);
    rest["palette"]["focus"]["focused_reason_text"] = json!("+20 stamina · +10 mana");
    let mut recovered = depleted.clone();
    recovered["palette"]["focus"]["focused_is_disabled"] = json!(false);
    // Actual30bd9cf ready-Cast observation publishes the cost here even enabled.
    recovered["palette"]["focus"]["focused_reason_text"] = json!("-5 mana");
    // Rested and actual NPC/narration draws are legal. No fake live mana field.
    recovered["palette"]["effects"]["rng_word_pos"] = json!("999");
    let mut log = recovered.clone();
    log["palette"]["focus"] = Value::Null;
    log["a11y"] = json!({"focused_entity":"UNIT-log","focused_label":null,"focus_marker_visible":true,"focused_rect":log["palette"]["effects"]["layout"]["logs"][0]});
    (depleted, rest, recovered, log)
}
fn rest_specimen(step: RestTailStep, values: &(Value, Value, Value, Value)) -> Value {
    match step {
        RestTailStep::Depleted => values.0.clone(),
        RestTailStep::FocusRest => values.1.clone(),
        RestTailStep::Reply => {
            let mut v = values.1.clone();
            v["palette"]["effects"]["rng_word_pos"] =
                values.2["palette"]["effects"]["rng_word_pos"].clone();
            v
        }
        RestTailStep::LogFocus
        | RestTailStep::BottomPng
        | RestTailStep::HomePng
        | RestTailStep::EndPng => values.3.clone(),
        RestTailStep::Clock(_) | RestTailStep::Enter => Value::Null,
        _ => values.2.clone(),
    }
}
#[test]
fn caster_review_rest_tail_missing_actual_input_and_populated_reader_is_red() {
    let values = rest_tail_values();
    let mut steps = Vec::new();
    let mut trace = Vec::new();
    prove_rest_tail(&mut trace, true, 390., 844., |step, _| {
        steps.push(step);
        Ok(rest_specimen(step, &values))
    })
    .unwrap();
    assert_eq!(
        steps.iter().filter(|s| **s == RestTailStep::Enter).count(),
        1,
        "old journey never executes Rest; no fake coverage"
    );
    assert_eq!(steps.first(), Some(&RestTailStep::Clock(false)));
    assert_eq!(steps.last(), Some(&RestTailStep::Clock(false)));
    for key in [
        RestTailStep::RecoveredPng,
        RestTailStep::BottomPng,
        RestTailStep::HomePng,
        RestTailStep::EndPng,
    ] {
        assert_eq!(steps.iter().filter(|s| **s == key).count(), 1);
    }
    let pause = steps
        .iter()
        .position(|s| *s == RestTailStep::Clock(true))
        .unwrap();
    assert!(
        steps
            .iter()
            .position(|s| *s == RestTailStep::Reply)
            .unwrap()
            < pause
    );
    assert!(
        steps
            .iter()
            .position(|s| *s == RestTailStep::FocusCast)
            .unwrap()
            < pause
    );
    assert_eq!(
        values.0["palette"]["effects"]["owner_checkpoint"],
        values.2["palette"]["effects"]["owner_checkpoint"],
        "effect application identity is NOT an action ordinal"
    );
    assert_eq!(
        values.2["save"]["current_mana"], 0,
        "persisted safe checkpoint is NOT the live mana pool"
    );
}

#[test]
fn caster_review_rest_tail_transient_and_coalesced_both_preserve_real_checkpoint_semantics() {
    for phone in [true, false] {
        for transient in [true, false] {
            let values = if phone {
                rest_tail_values()
            } else {
                rest_desktop_values()
            };
            let (width, height) = if phone { (390., 844.) } else { (1280., 800.) };
            let mut paused = true; // actual preceding prefix will already be false
            let mut inputs = 0;
            let mut polled = false;
            let mut trace = Vec::new();
            prove_rest_tail(&mut trace, phone, width, height, |step, _| {
                match step {
                    RestTailStep::Clock(value) => paused = value,
                    RestTailStep::Enter => {
                        assert!(!paused);
                        inputs += 1;
                    }
                    RestTailStep::Reply => {
                        assert!(!paused);
                        if transient && !polled {
                            polled = true;
                            let mut active = values.1.clone();
                            active["palette"]["effects"]["turn"] = json!(ENEMY);
                            active["palette"]["effects"]["presentation_busy"] = json!(true);
                            active["palette"]["focus"]["focused_is_disabled"] = json!(true);
                            active["palette"]["focus"]["focused_reason_text"] =
                                json!("Se așteaptă finalizarea acțiunii precedente.");
                            return Ok(active);
                        }
                    }
                    RestTailStep::Baseline
                    | RestTailStep::RecoveredPng
                    | RestTailStep::LogFocus
                    | RestTailStep::BottomPng
                    | RestTailStep::HomePng
                    | RestTailStep::EndPng => assert!(paused),
                    _ => assert!(!paused),
                }
                Ok(rest_specimen(step, &values))
            })
            .unwrap();
            assert_eq!(inputs, 1);
            assert!(!paused);
            let reply = trace
                .iter()
                .find(|r| r["phase"] == "rest-natural-reply-settled-before-validation")
                .unwrap();
            assert_eq!(reply["transient_enemy_or_busy_observed"], transient);
            assert!(
                trace
                    .iter()
                    .any(|r| r["phase"] == "rest-reader-tail-protocol-complete")
            );
        }
    }
}

#[test]
fn caster_review_rest_tail_wrong_or_missing_evidence_fatal_before_any_healed_sample() {
    // Unit corruption matrix, NOT actual browser negative execution.
    let bad = vec![
        (RestTailStep::Depleted, "/save/current_mana", json!(5)),
        (
            RestTailStep::Depleted,
            "/palette/focus/focused_is_disabled",
            json!(false),
        ),
        (
            RestTailStep::FocusRest,
            "/palette/focus/focused_id",
            json!(CAST),
        ),
        (
            RestTailStep::FocusRest,
            "/palette/focus/focused_is_disabled",
            json!(true),
        ),
        (
            RestTailStep::FocusRest,
            "/palette/focus/focused_is_category",
            json!(true),
        ),
        (
            RestTailStep::FocusRest,
            "/palette/phone/visible_category_count",
            json!(5),
        ),
        (
            RestTailStep::FocusRest,
            "/palette/phone/open_action_ids",
            json!(["rest", CAST]),
        ),
        (
            RestTailStep::FocusRest,
            "/palette/phone/min_target_size",
            json!(0),
        ),
        (RestTailStep::FocusRest, "/motion/player_x", Value::Null),
        (RestTailStep::FocusRest, "/save/current_mana", json!(10)),
        (RestTailStep::Reply, "/screen", json!("FightResult")),
        (
            RestTailStep::Reply,
            "/palette/effects/presentation_busy",
            json!(true),
        ),
        (RestTailStep::Reply, "/palette/effects/turn", json!(ENEMY)),
        (
            RestTailStep::Reply,
            "/palette/effects/owner_checkpoint",
            Value::Null,
        ),
        (RestTailStep::Reply, "/motion/camera_x", Value::Null),
        (
            RestTailStep::FocusCast,
            "/palette/focus/focused_is_disabled",
            json!(true),
        ),
        (
            RestTailStep::FocusCast,
            "/palette/focus/focused_reason_text",
            json!("Mana insuficientă"),
        ),
        (RestTailStep::FocusCast, "/palette/button_count", json!(2)),
        (
            RestTailStep::Baseline,
            "/palette/effects/presentation_busy",
            json!(true),
        ),
        (
            RestTailStep::RecoveredPng,
            "/palette/effects/owner_checkpoint",
            json!("wrong effect owner"),
        ),
        (RestTailStep::RecoveredPng, "/save/current_mana", json!(10)),
        (RestTailStep::LogFocus, "/a11y/focused_entity", Value::Null),
        (
            RestTailStep::LogFocus,
            "/a11y/focus_marker_visible",
            json!(false),
        ),
        (
            RestTailStep::LogFocus,
            "/a11y/focused_label",
            json!("fabricated Log label"),
        ),
        (RestTailStep::LogFocus, "/a11y/focused_rect/x", json!(999)),
        (
            RestTailStep::LogFocus,
            "/palette/focus",
            json!({"focused_id":CAST}),
        ),
        (
            RestTailStep::LogFocus,
            "/palette/effects/layout/logs",
            json!([]),
        ),
        (
            RestTailStep::BottomPng,
            "/palette/effects/layout/logs",
            json!([{"x":0,"y":0,"width":10,"height":10},{"x":0,"y":0,"width":10,"height":10}]),
        ),
        (
            RestTailStep::HomePng,
            "/palette/effects/rng_word_pos",
            json!("wrong RNG"),
        ),
        (RestTailStep::HomePng, "/motion/player_staged_x", json!(-1)),
        (RestTailStep::EndPng, "/palette/effects/turn", json!(ENEMY)),
        (RestTailStep::EndPng, "/motion/parallax/0/x", Value::Null),
    ];
    for (bad_step, path, replacement) in bad {
        let values = rest_tail_values();
        let mut steps = Vec::new();
        let mut trace = Vec::new();
        let result = prove_rest_tail(&mut trace, true, 390., 844., |step, _| {
            steps.push(step);
            let mut v = rest_specimen(step, &values);
            if step == bad_step {
                *v.pointer_mut(path).expect(path) = replacement.clone();
            }
            Ok(v)
        });
        assert!(result.is_err(), "must reject {bad_step:?} {path}");
        assert_eq!(steps.last(), Some(&RestTailStep::Clock(false)));
        let perpetual_live = bad_step == RestTailStep::Reply
            && matches!(
                path,
                "/palette/effects/presentation_busy" | "/palette/effects/turn"
            );
        assert_eq!(
            steps.iter().filter(|s| **s == bad_step).count(),
            if perpetual_live { 1200 } else { 1 },
            "legal perpetual live progress exhausts SAME bound; invalid evidence never heals"
        );
        assert!(trace.iter().any(|r| r["phase"] == "rest-reader-tail-fatal"));
        assert!(
            trace
                .iter()
                .any(|r| r["observation"].pointer(path) == Some(&replacement)),
            "offending observation retained before gate: {path}"
        );
    }
}

#[test]
fn caster_review_rest_tail_transport_and_false_ack_errors_always_fail_with_cleanup() {
    for bad_step in [
        RestTailStep::Clock(false),
        RestTailStep::Clock(true),
        RestTailStep::Enter,
        RestTailStep::Reply,
        RestTailStep::HomePng,
    ] {
        let values = rest_tail_values();
        let mut steps = Vec::new();
        let mut trace = Vec::new();
        let result = prove_rest_tail(&mut trace, true, 390., 844., |step, _| {
            steps.push(step);
            if step == bad_step {
                return Err("UNIT injected transport/ACK error".into());
            }
            Ok(rest_specimen(step, &values))
        });
        assert!(result.is_err());
        assert_eq!(steps.last(), Some(&RestTailStep::Clock(false)));
        assert!(trace.iter().any(|r| r["phase"] == "rest-reader-tail-fatal"));
    }
    let values = rest_tail_values();
    let mut false_acks = 0;
    let mut trace = Vec::new();
    let result = prove_rest_tail(&mut trace, true, 390., 844., |step, _| {
        if step == RestTailStep::Clock(false) {
            false_acks += 1;
            if false_acks == 2 {
                return Err("UNIT cleanup false ACK failed after successful capture".into());
            }
        }
        Ok(rest_specimen(step, &values))
    });
    assert!(result.is_err());
    assert_eq!(false_acks, 2);
    assert!(
        trace
            .iter()
            .any(|r| r["failed_step"] == "Clock(false) cleanup")
    );
}

// Synthetic protocol envelope with geometry copied from original a9c0123
// FocusRest failure. Raw UNION bottom816 is NOT a measured scroll viewport.
fn rest_desktop_actual_shape() -> Value {
    let (_, mut v) = depleted_actual_pair();
    v["palette"]["fits"] = json!(false);
    v["palette"]["focus"]["focused_id"] = json!("rest");
    v["palette"]["focus"]["focused_is_disabled"] = json!(false);
    v["palette"]["focus"]["focused_reason_text"] = json!("+20 stamina · +10 mana");
    v["palette"]["effects"]["layout"]["palette"]["y"] = json!(202);
    v["palette"]["effects"]["layout"]["logs"][0]["height"] = json!(66);
    v["a11y"]["focused_entity"] = json!("539v0");
    v["a11y"]["focused_rect"]["y"] = json!(636);
    for target in v["a11y"]["targets"].as_array_mut().unwrap() {
        if target["width"] == 152 {
            target["y"] = json!(target["y"].as_f64().unwrap() + 56.);
        }
    }
    v
}
fn rest_desktop_values() -> (Value, Value, Value, Value) {
    let (_, mut depleted) = depleted_actual_pair();
    depleted["save"]["lap"] = json!(1);
    depleted["save"]["ladder_progress"] = json!(2);
    depleted["save"]["seeded_opponent"] = Value::Null;
    depleted["motion"]["generated_opponent"] = Value::Null;
    let mut rest = rest_desktop_actual_shape();
    rest["save"] = depleted["save"].clone();
    rest["motion"]["generated_opponent"] = Value::Null;
    let mut recovered = depleted.clone();
    recovered["palette"]["focus"]["focused_is_disabled"] = json!(false);
    recovered["palette"]["focus"]["focused_reason_text"] = json!("-5 mana");
    recovered["palette"]["effects"]["rng_word_pos"] = json!("999");
    (depleted, rest, recovered.clone(), recovered)
}
#[test]
fn caster_review_rest_focus_raw_union_false_is_not_viewport_overflow() {
    let values = rest_desktop_values();
    assert_eq!(values.1["palette"]["fits"], false);
    assert_eq!(
        values.1["palette"]["effects"]["layout"]["palette"]["y"],
        202
    );
    let mut trace = Vec::new();
    prove_rest_tail(&mut trace, false, 1280., 800., |step, _| {
        Ok(rest_specimen(step, &values))
    }).expect("original actual-shape Rest is fully visible; all-content fitsfalse is intended scroller behavior, not a viewport test");
    assert_eq!(
        values.1["palette"]["fits"], false,
        "never normalize actual raw diagnostics"
    );
}

#[test]
fn caster_review_rest_focus_strict_actual_target_not_all_unfocused_scroll_content() {
    let good = rest_desktop_actual_shape();
    rest_desktop_focused(&good, 1280., 800.).unwrap();
    let bad = vec![
        ("/palette/button_count", json!(10)),
        ("/palette/fits", Value::Null),
        ("/palette/phone", json!({"garbage":true})),
        ("/palette/effects/layout/mobile", json!(true)),
        ("/palette/focus/focused_id", json!(CAST)),
        ("/palette/focus/focused_is_category", json!(true)),
        ("/palette/focus/focused_is_disabled", json!(true)),
        ("/palette/focus/focus_marker_visible", json!(false)),
        ("/a11y/focus_marker_visible", json!(false)),
        ("/a11y/focused_entity", Value::Null),
        ("/a11y/focused_entity", json!("")),
        ("/a11y/focused_rect", Value::Null),
        ("/a11y/focused_rect/width", json!(43)),
        ("/a11y/focused_rect/height", json!(43)),
        ("/a11y/focused_rect/x", json!(1250)),
        ("/a11y/focused_rect/x", json!(0)),
        ("/a11y/focused_rect/y", json!(772)),
        ("/a11y/focused_rect/y", Value::Null),
        ("/a11y/targets", Value::Null),
        ("/a11y/targets/0/width", json!(0)),
        ("/a11y/targets/0/x", Value::Null),
        ("/palette/effects/layout/window/height", json!(799)),
        ("/palette/effects/layout/window/x", json!(1)),
        ("/palette/effects/layout/stage/height", json!(0)),
        ("/palette/effects/layout/stage/x", json!(-1)),
        ("/palette/effects/layout/stage/width", Value::Null),
        ("/palette/effects/layout/palette/height", json!(0)),
        ("/palette/effects/layout/panels", json!([])),
        ("/palette/effects/layout/panels/0/side", json!("Player")),
        ("/palette/effects/layout/panels/0/rect/height", Value::Null),
        (
            "/palette/effects/layout/panels/0/rect",
            good["a11y"]["focused_rect"].clone(),
        ),
        ("/palette/effects/layout/fighters", json!([])),
        (
            "/palette/effects/layout/fighters/0",
            good["a11y"]["focused_rect"].clone(),
        ),
        ("/palette/effects/layout/logs", json!([])),
        (
            "/palette/effects/layout/logs/0",
            good["a11y"]["focused_rect"].clone(),
        ),
        ("/palette/effects/layout/logs/0/width", json!(-1)),
    ];
    for (path, replacement) in bad {
        let mut v = good.clone();
        *v.pointer_mut(path).expect(path) = replacement;
        assert!(
            rest_desktop_focused(&v, 1280., 800.).is_err(),
            "must reject {path}"
        );
    }
    let mut duplicate_panels = good.clone();
    duplicate_panels["palette"]["effects"]["layout"]["panels"][1]["rect"] =
        duplicate_panels["palette"]["effects"]["layout"]["panels"][0]["rect"].clone();
    assert!(rest_desktop_focused(&duplicate_panels, 1280., 800.).is_err());
    let mut missing_cast = good.clone();
    missing_cast["a11y"]["targets"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert!(rest_desktop_focused(&missing_cast, 1280., 800.).is_err());
    let mut duplicate = good.clone();
    duplicate["a11y"]["targets"][11] = duplicate["a11y"]["targets"][10].clone();
    assert!(rest_desktop_focused(&duplicate, 1280., 800.).is_err());
    let mut absent_match = good.clone();
    absent_match["a11y"]["focused_rect"]["y"] = json!(635);
    assert!(rest_desktop_focused(&absent_match, 1280., 800.).is_err());
    for group in ["fighters", "logs"] {
        let mut duplicate = good.clone();
        let rect = duplicate["palette"]["effects"]["layout"][group][0].clone();
        duplicate["palette"]["effects"]["layout"][group] = json!([rect, rect]);
        assert!(rest_desktop_focused(&duplicate, 1280., 800.).is_err());
    }
    // Other raw targets outside stage/window are legitimate unfocused scroll
    // content. No fabricated viewport or fake 'all targets visible' inference.
    let mut offscreen_cast = good.clone();
    offscreen_cast["a11y"]["targets"][11]["y"] = json!(900);
    rest_desktop_focused(&offscreen_cast, 1280., 800.).unwrap();
    assert_eq!(offscreen_cast["palette"]["fits"], false);
}
