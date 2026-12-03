//! #181 additive tail ONLY after every original legacy receipt. Real keys,
//! existing read-only facts/save, existing pause cleanup; no state/RNG/time jumps.
use super::*;
use serde_json::{Value, json};
use std::collections::HashSet;
use std::path::Path;
#[path = "caster_review_tests.rs"]
#[cfg(test)]
mod review_tests;

fn validate_first_cast(before: &Value, first: &Value) -> Result<(), String> {
    let a = core(before);
    let b = core(first);
    unchanged_motion(before, first)?;
    if a["turn"] != PLAYER
        || a["busy"] != false
        || b["busy"] != true
        || b["turn"] != ENEMY
        || b["word"] != a["word"]
        || b["next"] != a["next"]
    {
        return Err(format!(
            "FIRST Cast wrong turn or consumed RNG: before={a} FIRST={b}"
        ));
    }
    Ok(())
}

fn acquire_first_cast(
    before: &Value,
    trace: &mut Vec<Value>,
    mut next: impl FnMut(usize, &mut Vec<Value>) -> Result<Value, String>,
) -> Result<Value, String> {
    for frame in 0..FOCUS_SETTLE_MAX_FRAMES {
        let value = next(frame, trace)?;
        if value["palette"]["effects"]["presentation_busy"] == true {
            trace.push(json!({"phase":"FIRST-Cast-observed-before-validation","frame":frame,"observation":value}));
            validate_first_cast(before, &value)?;
            return Ok(value);
        }
    }
    Err("real Cast never accepted while held".into())
}

const PLAYER: &str = "CombatTurn { side: Player, over: false }";
const ENEMY: &str = "CombatTurn { side: Enemy, over: false }";
const CAST: &str = "cast-descantec-de-foc";

// Checkpoint's EXISTING read protocol requires a JS STRING, not a remote object.
const OBSERVATION_SCRIPT: &str = "JSON.stringify({screen:localStorage.getItem('rff_review_screen_v1'),palette:JSON.parse(localStorage.getItem('rff_review_palette_v1')),motion:JSON.parse(localStorage.getItem('rff_review_motion_v1')),a11y:JSON.parse(localStorage.getItem('rff_review_a11y_v1')),save:JSON.parse(localStorage.getItem('rff_save_v1'))})";
fn raw_observation(checkpoint: &Checkpoint) -> Result<String, String> {
    checkpoint
        .eval_string(OBSERVATION_SCRIPT)?
        .ok_or_else(|| "existing observation query returned no JSON string".into())
}
fn decode_observation(raw: &str) -> Result<Value, String> {
    serde_json::from_str(raw)
        .map_err(|error| format!("observation decode failed: {error}; ORIGINAL raw string: {raw}"))
}
fn observe(checkpoint: &Checkpoint) -> Result<Value, String> {
    decode_observation(&raw_observation(checkpoint)?)
}
fn record_observation(
    checkpoint: &Checkpoint,
    trace: &mut Vec<Value>,
    phase: &str,
) -> Result<Value, String> {
    let raw = raw_observation(checkpoint)?;
    // Retain the actual available wire string BEFORE attempting JSON decoding.
    trace.push(json!({"phase":phase,"raw_json_before_decode":raw}));
    decode_observation(&raw)
}
fn core(value: &Value) -> Value {
    let effects = &value["palette"]["effects"];
    json!({"owner":effects["owner_checkpoint"],"word":effects["rng_word_pos"],"next":effects["next_roll"],"turn":effects["turn"],"busy":effects["presentation_busy"],"motion":value["motion"]})
}
fn ready(value: &Value) -> bool {
    value["screen"] == "Fight"
        && value["palette"]["effects"]["turn"] == PLAYER
        && value["palette"]["effects"]["presentation_busy"] == false
}
fn next_focus(checkpoint: &Checkpoint) -> Result<Value, String> {
    let before = observe(checkpoint)?["a11y"]["focused_entity"].clone();
    checkpoint.press_key("ArrowRight")?;
    for _ in 0..FOCUS_SETTLE_MAX_FRAMES {
        checkpoint.wait_for_frame()?;
        let now = observe(checkpoint)?;
        if now["a11y"]["focused_entity"] != before {
            return Ok(now);
        }
    }
    Err("real ArrowRight did not move focus; do not inject focus".into())
}
fn focus(checkpoint: &Checkpoint, predicate: impl Fn(&Value) -> bool) -> Result<Value, String> {
    let mut value = observe(checkpoint)?;
    let mut seen = HashSet::new();
    for _ in 0..100 {
        if predicate(&value) {
            return Ok(value);
        }
        if let Some(entity) = value["a11y"]["focused_entity"].as_str()
            && !seen.insert(entity.to_owned())
        {
            break;
        }
        value = next_focus(checkpoint)?;
    }
    Err(format!(
        "requested real control absent from complete focus cycle: {value}"
    ))
}
fn label(checkpoint: &Checkpoint, label: &str) -> Result<(), String> {
    focus(checkpoint, |value| value["a11y"]["focused_label"] == label)?;
    checkpoint.press_key("Enter")?;
    for _ in 0..3 {
        checkpoint.wait_for_frame()?;
    }
    Ok(())
}
fn action(checkpoint: &Checkpoint, id: &str, category: &str, phone: bool) -> Result<Value, String> {
    if phone && observe(checkpoint)?["palette"]["phone"]["open_category"] != category {
        focus(checkpoint, |value| {
            value["palette"]["focus"]["focused_id"] == category
                && value["palette"]["focus"]["focused_is_category"] == true
        })?;
        checkpoint.press_key("Enter")?;
        wait_for_open_category(checkpoint, category)?;
    }
    focus(checkpoint, |value| {
        value["palette"]["focus"]["focused_id"] == id
            && value["palette"]["focus"]["focused_is_category"] == false
    })
}
fn screen(checkpoint: &Checkpoint, expected: &str) -> Result<Value, String> {
    for _ in 0..FOCUS_SETTLE_MAX_FRAMES {
        checkpoint.wait_for_frame()?;
        let value = observe(checkpoint)?;
        if value["screen"] == expected {
            return Ok(value);
        }
    }
    Err(format!(
        "natural screen transition never reached {expected}: {}",
        observe(checkpoint)?
    ))
}
fn live_boundary(checkpoint: &Checkpoint, trace: &mut Vec<Value>) -> Result<Value, String> {
    let start = Instant::now();
    for frame in 0..1200 {
        checkpoint.wait_for_frame()?;
        let value = record_observation(checkpoint, trace, "live-reply-raw-before-decode")?;
        trace.push(
            json!({"phase":"live-natural-reply-or-result","frame":frame,"observation":value}),
        );
        if ready(&value) || value["screen"] == "FightResult" {
            return Ok(value);
        }
        if value["screen"] == "GameOver" || value["screen"] == "Victory" {
            return Err(format!(
                "unexpected natural terminal screen; no seed/policy repair: {value}"
            ));
        }
        if start.elapsed() > Duration::from_secs(30) {
            break;
        }
    }
    Err("live natural reply/progression did not finish; never advance timers manually".into())
}
fn clock(checkpoint: &Checkpoint, paused: bool, trace: &mut Vec<Value>) -> Result<(), String> {
    let command = json!({"cmd":"setTimePaused","paused":paused});
    trace.push(
        json!({"phase":"existing-clock-command","raw":command,"before":observe(checkpoint)?}),
    );
    send_command(checkpoint, command)?;
    trace.push(json!({"phase":"existing-clock-command-acknowledged","paused":paused,"after":observe(checkpoint)?}));
    Ok(())
}
fn png(
    checkpoint: &Checkpoint,
    viewport: &ViewportSpec,
    dir: &Path,
    name: &str,
) -> Result<(), String> {
    artifacts::write_artifact(
        dir,
        name,
        checkpoint.screenshot_png(viewport.width, viewport.height)?,
    )
    .map_err(|error| error.to_string())?;
    Ok(())
}
fn assert_build(save: &Value) -> Result<(), String> {
    if save["version"] != 6
        || save["attrs"]["magie"] != 5
        || save["known_spells"] != json!(["descantec-de-foc"])
    {
        return Err(format!("natural Ucenic V6 build/knowledge wrong: {save}"));
    }
    Ok(())
}
fn assert_membership(value: &Value, phone: bool, width: f64, height: f64) -> Result<(), String> {
    let palette = &value["palette"];
    if palette["focus"]["focused_id"] != CAST || palette["focus"]["focused_is_category"] != false {
        return Err("actual Cast ID/focus membership missing".into());
    }
    if !phone {
        if palette["button_count"] != 11 || palette["fits"] != true {
            return Err("desktop caster needs11 actions and stage fit".into());
        }
        return Ok(());
    }
    let data = &palette["phone"];
    if data["visible_category_count"] != 6
        || palette["button_count"] != 1
        || data["open_category"] != "spells"
        || data["open_action_ids"] != json!([CAST])
        || data["fits_in_window"] != true
        || data["min_target_size"]
            .as_f64()
            .is_none_or(|n| !n.is_finite() || n < 44.)
    {
        return Err(
            "phone caster must expose6 categories/one exact Cast and44px/window fit".into(),
        );
    }
    for key in [
        "overlaps_status_panels",
        "overlaps_fighter_region",
        "overlaps_log_panel",
    ] {
        if data[key] != false {
            return Err(format!("phone overlap proof failed: {key}"));
        }
    }
    let targets = data["targets"]
        .as_array()
        .ok_or("missing actual phone targets")?;
    if targets.len() != 7 {
        return Err("phone targets must be6 categories plus Cast".into());
    }
    let layout = &palette["effects"]["layout"];
    let region = box_rect(&layout["palette"])?;
    let window = [0., 0., width, height];
    if box_rect(&layout["window"])? != window {
        return Err("actual phone window differs from requested viewport".into());
    }
    let mut obstacles = Vec::new();
    let panels = layout["panels"]
        .as_array()
        .filter(|items| items.len() == 2)
        .ok_or("missing actual two status panels")?;
    for panel in panels {
        obstacles.push(box_rect(&panel["rect"])?);
    }
    for key in ["fighters", "logs"] {
        let values = layout[key]
            .as_array()
            .filter(|items| !items.is_empty())
            .ok_or_else(|| format!("missing actual {key} rectangles"))?;
        for value in values {
            obstacles.push(box_rect(value)?);
        }
    }
    let mut actual = Vec::new();
    for target in targets {
        let rect = box_rect(target)?;
        if rect[2] < 44.
            || rect[3] < 44.
            || !contains_rect(window, rect)
            || !contains_rect(region, rect)
        {
            return Err(format!(
                "clipped/small/outside actual phone target: {target}"
            ));
        }
        if obstacles
            .iter()
            .any(|obstacle| overlaps_rect(*obstacle, rect))
        {
            return Err("actual phone target overlaps status/fighter/log geometry".into());
        }
        for other in &actual {
            if overlaps_rect(*other, rect) {
                return Err("actual phone targets overlap each other".into());
            }
        }
        actual.push(rect);
    }
    Ok(()) // phone intentionally does NOT require letterboxed-stage fit.
}
fn box_rect(value: &Value) -> Result<[f64; 4], String> {
    let mut out = [0.; 4];
    for (i, key) in ["x", "y", "width", "height"].iter().enumerate() {
        out[i] = value[key]
            .as_f64()
            .filter(|n| n.is_finite())
            .ok_or_else(|| format!("missing/nonfinite rect {key}"))?;
    }
    if out[2] <= 0. || out[3] <= 0. {
        return Err("nonpositive actual target rectangle".into());
    }
    Ok(out)
}
fn contains_rect(a: [f64; 4], b: [f64; 4]) -> bool {
    b[0] >= a[0] && b[1] >= a[1] && b[0] + b[2] <= a[0] + a[2] && b[1] + b[3] <= a[1] + a[3]
}
fn overlaps_rect(a: [f64; 4], b: [f64; 4]) -> bool {
    a[0] < b[0] + b[2] && a[0] + a[2] > b[0] && a[1] < b[1] + b[3] && a[1] + a[3] > b[1]
}
fn motion(value: &Value) -> Result<Vec<f64>, String> {
    let raw = value
        .get("motion")
        .ok_or("missing actual motion observation")?;
    let mut out = Vec::new();
    for key in [
        "player_x",
        "player_staged_x",
        "enemy_x",
        "enemy_staged_x",
        "camera_x",
        "camera_y",
    ] {
        out.push(
            raw[key]
                .as_f64()
                .filter(|n| n.is_finite())
                .ok_or_else(|| format!("missing/nonfinite actual motion {key}"))?,
        );
    }
    let parallax = raw["parallax"]
        .as_array()
        .ok_or("missing actual parallax observation")?;
    for layer in parallax {
        for key in ["base_x", "x"] {
            out.push(
                layer[key]
                    .as_f64()
                    .filter(|n| n.is_finite())
                    .ok_or("nonfinite/missing parallax coordinate")?,
            );
        }
    }
    Ok(out)
}
fn unchanged_motion(before: &Value, after: &Value) -> Result<(), String> {
    if motion(before)? != motion(after)? {
        return Err(
            "FIRST/held/postcapture actual/staged fighter, camera or parallax motion changed"
                .into(),
        );
    }
    Ok(())
}

pub(super) fn exercise(
    checkpoint: &Checkpoint,
    viewport: &ViewportSpec,
    dir: &Path,
) -> Result<(), String> {
    let mut trace = Vec::new();
    let result = journey(checkpoint, viewport, dir, &mut trace);
    let saved = artifacts::write_artifact(
        dir,
        "caster-chronology.json",
        serde_json::to_vec_pretty(&trace).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string());
    match (result, saved) {
        (Err(error), _) => Err(error),
        (Ok(()), Err(error)) => Err(error),
        (Ok(()), Ok(_)) => Ok(()),
    }
}
fn journey(
    checkpoint: &Checkpoint,
    viewport: &ViewportSpec,
    dir: &Path,
    trace: &mut Vec<Value>,
) -> Result<(), String> {
    let phone = viewport.name == "phone";
    let legacy = record_observation(checkpoint, trace, "legacy-tail-raw-before-decode")?;
    trace.push(
        json!({"phase":"AFTER-immutable-normal-130-162-169-170-receipts","observation":legacy}),
    );
    checkpoint.press_key("Escape")?;
    for _ in 0..3 {
        checkpoint.wait_for_frame()?;
    }
    label(checkpoint, "Abandonează")?;
    screen(checkpoint, "MainMenu")?;
    let abandoned = record_observation(checkpoint, trace, "natural-Abandon-raw-before-decode")?;
    if !abandoned["save"].is_null() {
        return Err(format!("natural Abandon did not clear run: {abandoned}"));
    }
    // Disabled Continuă intentionally remains focusable. Prove its actual
    // keyboard activation is inert, NOT absence from the focus cycle.
    let mut labels = Vec::new();
    let mut seen = HashSet::new();
    let mut cycle_closed = false;
    let mut value = abandoned;
    for _ in 0..100 {
        if let Some(id) = value["a11y"]["focused_entity"].as_str()
            && !seen.insert(id.to_owned())
        {
            cycle_closed = true;
            break;
        }
        if let Some(name) = value["a11y"]["focused_label"].as_str() {
            labels.push(name.to_owned());
        }
        value = next_focus(checkpoint)?;
    }
    if !cycle_closed
        || !labels.iter().any(|name| name == "Continuă")
        || !labels.iter().any(|name| name == "Luptă nouă")
    {
        return Err(format!(
            "Continue-false focus-cycle proof failed: {labels:?}"
        ));
    }
    label(checkpoint, "Continuă")?;
    for _ in 0..8 {
        checkpoint.wait_for_frame()?;
        let unchanged = record_observation(
            checkpoint,
            trace,
            "disabled-Continue-Enter-raw-before-decode",
        )?;
        if unchanged["screen"] != "MainMenu" || !unchanged["save"].is_null() {
            return Err(format!(
                "disabled Continue activated or restored forfeited run: {unchanged}"
            ));
        }
    }
    trace.push(json!({"phase":"natural-Abandon-clearRun-Continuefalse","labels":labels,"observation":observe(checkpoint)?}));
    png(checkpoint, viewport, dir, "caster-abandoned-menu.png")?;
    // Approved cleanup ONLY after the natural forfeit + unchanged old receipts.
    clock(checkpoint, false, trace)?;
    label(checkpoint, "Luptă nouă")?;
    screen(checkpoint, "CharacterCreation")?;
    label(checkpoint, "Ucenicul Solomonar")?;
    label(checkpoint, "Începe")?;
    let town = screen(checkpoint, "Town")?;
    assert_build(&town["save"])?;
    if town["save"]["current_mana"] != 50 {
        return Err(format!("new positive hero not full50: {town}"));
    }
    trace.push(json!({"phase":"natural-Ucenic-confirmed-Town-full50","observation":town}));
    png(checkpoint, viewport, dir, "caster-town-new-run.png")?;
    label(checkpoint, "Luptă în arenă")?;
    screen(checkpoint, "Fight")?;
    live_boundary(checkpoint, trace)?;
    let spell = action(checkpoint, CAST, "spells", phone)?;
    assert_membership(&spell, phone, viewport.width as f64, viewport.height as f64)?;
    clock(checkpoint, true, trace)?;
    let before = record_observation(checkpoint, trace, "first-Cast-before-raw-decode")?;
    if !self::ready(&before) || before["palette"]["focus"]["focused_is_disabled"] != false {
        return Err(format!("first caster not ready/affordable: {before}"));
    }
    png(checkpoint, viewport, dir, "caster-before-first-cast.png")?;
    trace.push(json!({"phase":"real-cast-before-held-capture","observation":before}));
    checkpoint.press_key("Enter")?;
    let first = acquire_first_cast(&before, trace, |frame, trace| {
        checkpoint.wait_for_frame()?;
        record_observation(
            checkpoint,
            trace,
            &format!("FIRST-Cast-candidate-frame-{frame}-raw-before-decode"),
        )
    })?;
    let b = core(&first);
    trace.push(json!({"phase":"FIRST-real-cast-held-no-RNG","observation":first}));
    for frame in 1..=8 {
        checkpoint.wait_for_frame()?;
        let held = record_observation(checkpoint, trace, "held-Cast-raw-before-decode")?;
        validate_first_cast(&before, &held)?;
        if core(&held) != b {
            return Err(format!("held Cast core drifted at frame{frame}: {held}"));
        }
        trace.push(json!({"phase":"cast-held-sample","frame":frame,"observation":held}));
    }
    png(checkpoint, viewport, dir, "caster-FIRST-after-cast.png")?;
    let captured = record_observation(checkpoint, trace, "Cast-postcapture-raw-before-decode")?;
    validate_first_cast(&before, &captured)?;
    if core(&captured) != b {
        return Err("postcapture Cast core drifted".into());
    }
    // Restore live time BEFORE the pending reply, fight, Rest, results or saves.
    clock(checkpoint, false, trace)?;
    live_boundary(checkpoint, trace)?;
    let mut depleted = None;
    for fight in 1..=4 {
        for turn in 0..100 {
            let state = observe(checkpoint)?;
            if state["screen"] == "FightResult" {
                break;
            }
            if !self::ready(&state) {
                live_boundary(checkpoint, trace)?;
                continue;
            }
            let spell = action(checkpoint, CAST, "spells", phone)?;
            let chosen = if spell["palette"]["focus"]["focused_is_disabled"] == false {
                CAST
            } else {
                let strike = action(checkpoint, "quick-strike", "strikes", phone)?;
                if strike["palette"]["focus"]["focused_is_disabled"] == false {
                    "quick-strike"
                } else {
                    action(checkpoint, "rest", "utility", phone)?;
                    "rest"
                }
            };
            trace.push(json!({"phase":"real-live-player-input","fight":fight,"turn":turn,"action":chosen,"observation":observe(checkpoint)?}));
            checkpoint.press_key("Enter")?;
            // Observe acceptance before looking for completion; prevents treating
            // a stale pre-input Player snapshot as a completed reply.
            let before_core = core(&state);
            let mut accepted = false;
            for _ in 0..FOCUS_SETTLE_MAX_FRAMES {
                checkpoint.wait_for_frame()?;
                let now = observe(checkpoint)?;
                if core(&now) != before_core || now["screen"] != "Fight" {
                    accepted = true;
                    break;
                }
            }
            if !accepted {
                return Err(format!("real {chosen} input had no accepted endpoint"));
            }
            live_boundary(checkpoint, trace)?;
        }
        let result = screen(checkpoint, "FightResult")?;
        assert_build(&result["save"])?;
        trace.push(json!({"phase":"naturally-won-result-safe-V6-checkpoint","fight":fight,"observation":result}));
        artifacts::write_artifact(
            dir,
            &format!("caster-result-{fight}-save.json"),
            serde_json::to_vec_pretty(&result["save"]).map_err(|error| error.to_string())?,
        )
        .map_err(|error| error.to_string())?;
        png(
            checkpoint,
            viewport,
            dir,
            &format!("caster-result-{fight}.png"),
        )?;
        if result["save"]["current_mana"]
            .as_i64()
            .is_some_and(|mana| mana < 5)
        {
            depleted = Some(result["save"].clone());
            break;
        }
        label(checkpoint, "Continuă")?;
        screen(checkpoint, "Town")?;
        label(checkpoint, "Luptă în arenă")?;
        screen(checkpoint, "Fight")?;
        live_boundary(checkpoint, trace)?;
    }
    let result_save=depleted.ok_or("four naturally won fights did not produce a depleted safe save; no seed/bounds/repair workaround")?;
    // Use the ordinary Town checkpoint, AFTER normal next-opponent preparation,
    // for exact reload equality; never silently ignore encounter differences.
    label(checkpoint, "Continuă")?;
    screen(checkpoint, "Town")?;
    let town = record_observation(
        checkpoint,
        trace,
        "depleted-Town-checkpoint-raw-before-decode",
    )?;
    let depleted = town["save"].clone();
    assert_build(&depleted)?;
    if depleted["current_mana"] != result_save["current_mana"] {
        return Err("natural Town boundary refilled depleted mana".into());
    }
    artifacts::write_artifact(
        dir,
        "caster-depleted-town-save.json",
        serde_json::to_vec_pretty(&depleted).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    trace.push(json!({"phase":"actual-browser-reload-from-depleted-V6","save":depleted}));
    checkpoint.reload()?;
    wait_for_screen(checkpoint, "MainMenu", true)?;
    label(checkpoint, "Continuă")?;
    let restored = screen(checkpoint, "Town")?;
    if restored["save"] != depleted {
        return Err(format!(
            "reload/Continue changed depleted authoritative save: {restored}"
        ));
    }
    png(checkpoint, viewport, dir, "caster-reloaded-town.png")?;
    label(checkpoint, "Luptă în arenă")?;
    screen(checkpoint, "Fight")?;
    live_boundary(checkpoint, trace)?;
    let disabled = action(checkpoint, CAST, "spells", phone)?;
    assert_membership(
        &disabled,
        phone,
        viewport.width as f64,
        viewport.height as f64,
    )?;
    if disabled["palette"]["focus"]["focused_is_disabled"] != true
        || !disabled["palette"]["focus"]["focused_reason_text"]
            .as_str()
            .is_some_and(|reason| reason.to_lowercase().contains("man"))
    {
        return Err(format!(
            "depleted next-fight Cast must remain present and visibly mana-disabled: {disabled}"
        ));
    }
    prove_depleted_capture(
        trace,
        phone,
        viewport.width as f64,
        viewport.height as f64,
        |step, trace| match step {
            DepletedCaptureStep::Clock(paused) => {
                clock(checkpoint, paused, trace)?;
                Ok(Value::Null)
            }
            DepletedCaptureStep::Before => {
                record_observation(checkpoint, trace, "depleted-before-raw-before-decode")
            }
            DepletedCaptureStep::Enter => {
                checkpoint.press_key("Enter")?;
                Ok(Value::Null)
            }
            DepletedCaptureStep::Sample(frame) => {
                checkpoint.wait_for_frame()?;
                record_observation(
                    checkpoint,
                    trace,
                    &format!("depleted-sample-{frame}-raw-before-decode"),
                )
            }
            DepletedCaptureStep::PostPng => {
                png(
                    checkpoint,
                    viewport,
                    dir,
                    "caster-reloaded-next-fight-depleted.png",
                )?;
                record_observation(checkpoint, trace, "depleted-post-PNG-raw-before-decode")
            }
        },
    )?;
    let actual_a11y = capture_actual_a11y(checkpoint, dir, phone)?;
    trace.push(json!({"phase":"reloaded-next-fight-depleted-cast-inert","observation":observe(checkpoint)?,"actual_browser_a11y":actual_a11y}));
    rest_reader_tail(checkpoint, viewport, dir, phone, trace)?;
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RestTailStep {
    Clock(bool),
    Depleted,
    FocusRest,
    Enter,
    Reply,
    FocusCast,
    Baseline,
    RecoveredPng,
    LogFocus,
    BottomPng,
    HomePng,
    EndPng,
}
fn rest_ready(value: &Value, save: &Value) -> Result<(), String> {
    unchanged_motion(value, value)?;
    let effects = &value["palette"]["effects"];
    if !ready(value)
        || &value["save"] != save
        || !effects["owner_checkpoint"].is_string()
        || !effects["rng_word_pos"].is_string()
        || !effects["next_roll"].is_u64()
    {
        return Err(format!(
            "Rest tail requires ready Player/finite evidence/unchanged safe checkpoint: {value}"
        ));
    }
    Ok(())
}
fn rest_affordable(
    value: &Value,
    save: &Value,
    phone: bool,
    width: f64,
    height: f64,
) -> Result<(), String> {
    rest_ready(value, save)?;
    assert_membership(value, phone, width, height)?;
    if value["palette"]["focus"]["focused_is_disabled"] != false
        || value["palette"]["focus"]["focused_reason_text"]
            .as_str()
            .is_some_and(|s| s.to_lowercase().contains("insuf"))
    {
        return Err(format!(
            "actual Cast still mana-disabled after ONE real Rest/reply: {value}"
        ));
    }
    Ok(())
}
/// Rest-specific desktop geometry. `fits`/layout.palette are the RAW union
/// of ALL actions, not the clipped scroll viewport. Never normalize those
/// diagnostics or demand simultaneous visibility of unfocused scroll content.
/// The producer exposes no desktop CalculatedClip/viewport: actual PNG plus
/// unchanged native clip/reveal tests remain separate required evidence.
fn rest_desktop_focused(value: &Value, width: f64, height: f64) -> Result<(), String> {
    let palette = &value["palette"];
    let focus = &palette["focus"];
    let a11y = &value["a11y"];
    let layout = &palette["effects"]["layout"];
    if palette["button_count"] != 11
        || !palette["fits"].is_boolean()
        || !palette.get("phone").is_some_and(Value::is_null)
        || layout["mobile"] != false
        || focus["focused_id"] != "rest"
        || focus["focused_is_category"] != false
        || focus["focused_is_disabled"] != false
        || focus["focus_marker_visible"] != true
        || a11y["focus_marker_visible"] != true
        || !a11y["focused_entity"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
    {
        return Err(format!(
            "desktop Rest membership/real focus/markers missing: {value}"
        ));
    }
    let window = box_rect(&layout["window"])?;
    let stage = box_rect(&layout["stage"])?;
    box_rect(&layout["palette"])?; // RAW union diagnostic, NOT containment.
    let focused = box_rect(&a11y["focused_rect"])?;
    if window != [0., 0., width, height]
        || !contains_rect(window, stage)
        || focused[2] < 44.
        || focused[3] < 44.
        || !contains_rect(window, focused)
        || !contains_rect(stage, focused)
    {
        return Err(format!(
            "desktop focused Rest must be full44px inside ACTUAL stage/window: {value}"
        ));
    }
    let targets = a11y["targets"]
        .as_array()
        .filter(|v| v.len() == 12)
        .ok_or("desktop requires pause plus11 actual raw focus targets")?;
    let mut actual = Vec::new();
    for target in targets {
        let rect = box_rect(target)?;
        if rect[2] < 44. || rect[3] < 44. || actual.contains(&rect) {
            return Err(format!(
                "missing/small/duplicate raw desktop focus target: {target}"
            ));
        }
        // Unfocused targets may be intentionally outside the clipped viewport
        // and even the stage/window. Membership is NOT simultaneous painting.
        actual.push(rect);
    }
    if actual.iter().filter(|rect| **rect == focused).count() != 1 {
        return Err("focused Rest must uniquely match one actual raw target".into());
    }
    let panels = layout["panels"]
        .as_array()
        .filter(|v| v.len() == 2)
        .ok_or("missing actual two status panels")?;
    if panels.iter().filter(|v| v["side"] == "Player").count() != 1
        || panels.iter().filter(|v| v["side"] == "Enemy").count() != 1
    {
        return Err("ambiguous actual status panel sides".into());
    }
    let mut obstacles = Vec::new();
    for panel in panels {
        let rect = box_rect(&panel["rect"])?;
        if obstacles.contains(&rect) {
            return Err("duplicate actual status panel rectangle".into());
        }
        obstacles.push(rect);
    }
    for key in ["fighters", "logs"] {
        let values = layout[key]
            .as_array()
            .filter(|v| {
                if key == "fighters" {
                    v.len() == 2
                } else {
                    !v.is_empty()
                }
            })
            .ok_or_else(|| format!("missing/ambiguous actual {key}"))?;
        let mut group = Vec::new();
        for value in values {
            let rect = box_rect(value)?;
            if group.contains(&rect) {
                return Err(format!("duplicate actual {key} obstacle"));
            }
            group.push(rect);
            obstacles.push(rect);
        }
    }
    if obstacles.iter().any(|rect| overlaps_rect(focused, *rect)) {
        return Err(format!(
            "focused Rest overlaps actual status/fighter/log obstacle: {value}"
        ));
    }
    Ok(())
}
fn rest_log_focused(value: &Value) -> Result<bool, String> {
    let logs = value["palette"]["effects"]["layout"]["logs"]
        .as_array()
        .filter(|v| v.len() == 1)
        .ok_or("missing/ambiguous actual Log rectangle")?;
    let rect = box_rect(&logs[0])?;
    let a11y = &value["a11y"];
    if a11y["focused_rect"].is_null() {
        return Ok(false);
    }
    let focused = box_rect(&a11y["focused_rect"])?;
    Ok(focused == rect
        && a11y["focused_entity"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
        && a11y.get("focused_label").is_some_and(Value::is_null)
        && a11y["focus_marker_visible"] == true
        && value["palette"].get("focus").is_some_and(Value::is_null))
}
fn rest_readonly(
    before: &Value,
    after: &Value,
    phase: &str,
    trace: &mut Vec<Value>,
) -> Result<(), String> {
    let mut delta = Vec::new();
    core_differences(&core(before), &core(after), "", &mut delta);
    trace.push(json!({"phase":phase,"observation":after,"before_core":core(before),"after_core":core(after),"field_differences":delta}));
    unchanged_motion(before, after)?;
    if core(before) != core(after) || !ready(after) || before["save"] != after["save"] {
        return Err(format!(
            "{phase}: settled read-only full core/save drift: {delta:?}; {after}"
        ));
    }
    Ok(())
}
/// THIS journey's nonboss Vârcolac/active legacy Rested narration only.
/// Boss-intro hold skips narration; RNG advancement is NOT a universal ACK.
fn rest_causal_scope(value: &Value) -> Result<(), String> {
    let save = &value["save"];
    if save["lap"] != 1
        || save["ladder_progress"] != 2
        || !save.get("seeded_opponent").is_some_and(Value::is_null)
        || !value["motion"]
            .get("generated_opponent")
            .is_some_and(Value::is_null)
    {
        return Err("Rest RNG witness outside audited nonboss first-lap progress2/nonseeded scope; no guessed narration ACK".into());
    }
    Ok(())
}
fn rest_word(value: &Value) -> Result<u128, String> {
    value["palette"]["effects"]["rng_word_pos"]
        .as_str()
        .filter(|s| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit()))
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| format!("malformed actual Rest RNG word-position counter: {value}"))
}
/// Live validation permits ordinary Enemy/busy progress, NEVER invalid context,
/// lost required focus, malformed evidence, nonfinite geometry or a changed save.
fn rest_live(
    value: &Value,
    save: &Value,
    expected: &str,
    phone: bool,
    width: f64,
    height: f64,
) -> Result<u128, String> {
    unchanged_motion(value, value)?;
    rest_causal_scope(value)?;
    let palette = &value["palette"];
    let effects = &palette["effects"];
    let focus = &palette["focus"];
    let ax = &value["a11y"];
    if value["screen"] != "Fight"
        || &value["save"] != save
        || ![json!(PLAYER), json!(ENEMY)].contains(&effects["turn"])
        || !effects["presentation_busy"].is_boolean()
        || !effects["owner_checkpoint"]
            .as_str()
            .is_some_and(|s| !s.is_empty())
        || !effects["next_roll"].as_u64().is_some_and(|n| n < 100)
        || !palette["fits"].is_boolean()
        || palette["button_count"] != if phone { 1 } else { 11 }
        || focus["focused_id"] != expected
        || focus["focused_is_category"] != false
        || !focus["focused_is_disabled"].is_boolean()
        || !focus
            .get("focused_reason_text")
            .is_some_and(|v| v.is_null() || v.is_string())
        || focus["focus_marker_visible"] != true
        || ax["focus_marker_visible"] != true
        || !ax["focused_entity"].as_str().is_some_and(|s| !s.is_empty())
    {
        return Err(format!(
            "invalid live Rest context/schema/required focus: {value}"
        ));
    }
    if expected == "rest" || effects["presentation_busy"] == true || effects["turn"] == ENEMY {
        // READY Rest must not release focus through an unknown disabled reason.
        // Known waiting captions may lag publication by one Update; enabled
        // actual cost labels/null are not disabled reasons or an input ACK.
        if focus["focused_is_disabled"] == true
            && !matches!(
                focus["focused_reason_text"].as_str(),
                Some("Se așteaptă finalizarea acțiunii precedente." | "Nu e rândul tău.")
            )
        {
            return Err(format!("unexpected live Rest disable reason: {value}"));
        }
    }
    let layout = &effects["layout"];
    if layout["mobile"] != phone
        || (!phone && !palette.get("phone").is_some_and(Value::is_null))
        || (phone
            && (palette["phone"]["visible_category_count"] != 6
                || palette["phone"]["open_category"]
                    != if expected == CAST {
                        "spells"
                    } else {
                        "utility"
                    }
                || palette["phone"]["open_action_ids"] != json!([expected])
                || palette["phone"]["fits_in_window"] != true
                || !palette["phone"]["min_target_size"]
                    .as_f64()
                    .is_some_and(|n| n.is_finite() && n >= 44.)))
    {
        return Err(format!(
            "invalid live Rest viewport/category schema: {value}"
        ));
    }
    let window = box_rect(&layout["window"])?;
    let stage = box_rect(&layout["stage"])?;
    let rect = box_rect(&ax["focused_rect"])?;
    box_rect(&layout["palette"])?; // raw union, NOT viewport containment
    if window != [0., 0., width, height]
        || !contains_rect(window, stage)
        || rect[2] < 44.
        || rect[3] < 44.
        || !contains_rect(window, rect)
        || (!phone && !contains_rect(stage, rect))
    {
        return Err(format!(
            "invalid live Rest focused target geometry: {value}"
        ));
    }
    let targets = ax["targets"]
        .as_array()
        .ok_or("missing actual live focus targets")?;
    let mut actual = Vec::new();
    for target in targets {
        let r = box_rect(target)?;
        if r[2] < 44. || r[3] < 44. || actual.contains(&r) {
            return Err("invalid/duplicate live raw target".into());
        }
        actual.push(r);
    }
    if actual.iter().filter(|r| **r == rect).count() != 1 {
        return Err("live focused rect not unique actual target".into());
    }
    let panels = layout["panels"]
        .as_array()
        .filter(|p| p.len() == 2)
        .ok_or("missing live status panels")?;
    if panels.iter().filter(|p| p["side"] == "Player").count() != 1
        || panels.iter().filter(|p| p["side"] == "Enemy").count() != 1
    {
        return Err("wrong live status panel identities".into());
    }
    let mut obstacles = Vec::new();
    for panel in panels {
        obstacles.push(box_rect(&panel["rect"])?);
    }
    if obstacles[0] == obstacles[1] {
        return Err("duplicate live panels".into());
    }
    for key in ["fighters", "logs"] {
        let rows = layout[key]
            .as_array()
            .filter(|r| !r.is_empty() && (key != "fighters" || r.len() == 2))
            .ok_or("missing live fighter/log geometry")?;
        let mut group = Vec::new();
        for row in rows {
            let r = box_rect(row)?;
            if group.contains(&r) {
                return Err("duplicate live fighter/log geometry".into());
            }
            group.push(r);
            obstacles.push(r);
        }
    }
    if obstacles.iter().any(|r| overlaps_rect(rect, *r)) {
        return Err("live focus overlaps status/fighter/log".into());
    }
    rest_word(value)
}
fn rest_live_budget(
    start: Instant,
    polls: usize,
    trace: &mut Vec<Value>,
    phase: &str,
) -> Result<(), String> {
    let elapsed = start.elapsed();
    trace.push(json!({"phase":"rest-live-budget","at":phase,"natural_polls":polls,"elapsed_seconds":elapsed.as_secs_f64(),"max_natural_polls":1200,"max_elapsed_seconds":30}));
    if elapsed > Duration::from_secs(30) || polls > 1200 {
        return Err(
            "ONE Rest lifecycle exhausted original1200poll/30s budget; no reset/grace/retry".into(),
        );
    }
    Ok(())
}
fn prove_rest_tail(
    trace: &mut Vec<Value>,
    phone: bool,
    width: f64,
    height: f64,
    mut step: impl FnMut(RestTailStep, &mut Vec<Value>) -> Result<Value, String>,
) -> Result<Value, String> {
    let mut phase = RestTailStep::Clock(false);
    let result = (|| {
        step(phase, trace)?; // Existing consumed ACK; NEVER pause live Rest/reply.
        phase = RestTailStep::Depleted;
        let before = step(phase, trace)?;
        trace.push(json!({"phase":"rest-prior-depleted-before-validation","observation":before}));
        depleted_baseline(&before, phone, width, height)?;
        let save = &before["save"];
        phase = RestTailStep::FocusRest;
        let focused = step(phase, trace)?;
        trace.push(json!({"phase":"rest-focused-before-validation","observation":focused}));
        rest_ready(&focused, save)?;
        let palette = &focused["palette"];
        if palette["focus"]["focused_id"] != "rest"
            || palette["focus"]["focused_is_category"] != false
            || palette["focus"]["focused_is_disabled"] != false
            || (phone
                && (palette["phone"]["visible_category_count"] != 6
                    || palette["button_count"] != 1
                    || palette["phone"]["open_category"] != "utility"
                    || palette["phone"]["open_action_ids"] != json!(["rest"])
                    || palette["phone"]["fits_in_window"] != true
                    || palette["phone"]["min_target_size"]
                        .as_f64()
                        .is_none_or(|v| !v.is_finite() || v < 44.)))
        {
            return Err(format!(
                "ONE ordinary Rest must be real focused enabled action with caster membership: {focused}"
            ));
        }
        if !phone {
            trace.push(json!({"phase":"rest-desktop-focused-geometry-before-validation","observation":focused,"raw_all_content_fits":palette["fits"],"raw_all_content_union":palette["effects"]["layout"]["palette"],"scope":"RAW focused-target stage/window/obstacle proof; NOT a published clip/viewport measurement"}));
            rest_desktop_focused(&focused, width, height)?;
        }
        rest_causal_scope(&focused)?;
        let before_word = rest_word(&focused)?;
        let live_start = Instant::now(); // ONE deadline BEFORE the ONE input.
        phase = RestTailStep::Enter;
        let input_record = trace.len();
        trace.push(json!({"phase":"rest-real-Enter-input-attempt","action":"rest","focused_before":focused,"transport_returned":false}));
        step(phase, trace)?; // Exactly ONE activation, NEVER retry.
        trace[input_record]["transport_returned"] = json!(true);
        let mut witnessed = false;
        let mut transient = false;
        let mut cast_focused = false;
        let mut last_word = before_word;
        let mut completed = None;
        for polls in 1..=1200 {
            phase = RestTailStep::Reply;
            rest_live_budget(live_start, polls - 1, trace, "before-poll")?;
            let mut value = step(phase, trace)?; // ONE raw real RAF, not bare live_boundary.
            trace.push(json!({"phase":"rest-live-before-validation","poll":polls,"state":if cast_focused {"Cast-live-completion"} else if witnessed {"AcceptedInFlight"} else {"Pending"},"observation":value}));
            rest_live_budget(live_start, polls, trace, "after-poll")?;
            let expected = if cast_focused { CAST } else { "rest" };
            let word = rest_live(&value, save, expected, phone, width, height)?;
            if word < last_word {
                return Err("Rest RNG moved backward/reseeded during single live lifecycle".into());
            }
            last_word = word;
            let active = value["palette"]["effects"]["turn"] == ENEMY
                || value["palette"]["effects"]["presentation_busy"] == true;
            transient |= active;
            if !witnessed && (active || word > before_word) {
                witnessed = true;
                trace.push(json!({"phase":"rest-FIRST-positive-causal-witness","poll":polls,"source":if active {"observed-Enemy-or-busy"} else {"audited-nonboss-legacy-RNG-advance"},"observation":value,"scope":"progress ONLY, not mana/reply/completion/action ordinal"}));
            }
            if !witnessed || active {
                continue;
            }
            rest_ready(&value, save)?;
            if !cast_focused {
                phase = RestTailStep::FocusCast;
                rest_live_budget(live_start, polls, trace, "before-focus-Cast-ONCE")?;
                value = step(phase, trace)?;
                trace.push(
                    json!({"phase":"rest-Cast-focus-ONCE-before-validation","observation":value}),
                );
                rest_live_budget(live_start, polls, trace, "after-focus-Cast-ONCE")?;
                let word = rest_live(&value, save, CAST, phone, width, height)?;
                if word < last_word {
                    return Err("Rest RNG moved backward/reseeded while focusing Cast".into());
                }
                last_word = word;
                cast_focused = true;
                let active = value["palette"]["effects"]["turn"] == ENEMY
                    || value["palette"]["effects"]["presentation_busy"] == true;
                transient |= active;
                if active {
                    continue;
                } // ordinary live progress in SAME budget, no second focus/input
            }
            trace.push(json!({"phase":"rest-natural-reply-settled-before-validation","observation":value,"transient_enemy_or_busy_observed":transient,"coalescence_allowed":true,"effect_checkpoint_is_NOT_action_ordinal":true}));
            trace.push(
                json!({"phase":"rest-affordable-Cast-before-validation","observation":value}),
            );
            rest_affordable(&value, save, phone, width, height)?;
            completed = Some(value);
            break;
        }
        completed.ok_or("ONE Rest lifecycle exhausted1200 natural polls without witnessed completed affordable Cast; no retry/grace")?;
        phase = RestTailStep::Clock(true);
        step(phase, trace)?; // Only AFTER actual reply has returned ready.
        phase = RestTailStep::Baseline;
        let baseline = step(phase, trace)?;
        trace
            .push(json!({"phase":"rest-settled-capture-before-validation","observation":baseline}));
        rest_affordable(&baseline, save, phone, width, height)?;
        phase = RestTailStep::RecoveredPng;
        let mut after = step(phase, trace)?;
        rest_readonly(&baseline, &after, "rest-recovered-post-PNG", trace)?;
        rest_affordable(&after, save, phone, width, height)?;
        if phone {
            for next in [
                RestTailStep::LogFocus,
                RestTailStep::BottomPng,
                RestTailStep::HomePng,
                RestTailStep::EndPng,
            ] {
                phase = next;
                after = step(phase, trace)?;
                rest_readonly(
                    &baseline,
                    &after,
                    &format!("rest-read-only-{phase:?}"),
                    trace,
                )?;
                if !rest_log_focused(&after)? {
                    return Err(format!(
                        "read-only Log not actually focused with unique geometry/marker/no action: {after}"
                    ));
                }
            }
        }
        trace.push(json!({"phase":"rest-reader-tail-protocol-complete","observation":after,"live_pool_evidence":"ACTUAL PNG must show10/50; NO numeric pool telemetry/save10 assertion","reader_evidence":"PHONE actual bottom/Home/End PNG content and overflow require inspection; NO byte/scroll-offset/native-as-raster claim"}));
        Ok(after)
    })();
    if let Err(error) = &result {
        trace.push(json!({"phase":"rest-reader-tail-fatal","failed_step":format!("{phase:?}"),"error":error}));
    }
    let cleanup = step(RestTailStep::Clock(false), trace);
    if let Err(error) = &cleanup {
        trace.push(json!({"phase":"rest-reader-tail-fatal","failed_step":"Clock(false) cleanup","error":error}));
    }
    match (result, cleanup) {
        (Err(error), Err(cleanup)) => Err(format!("{error}; false cleanup ALSO failed: {cleanup}")),
        (Err(error), _) | (Ok(_), Err(error)) => Err(error),
        (Ok(after), Ok(_)) => Ok(after),
    }
}
fn rest_reader_tail(
    checkpoint: &Checkpoint,
    viewport: &ViewportSpec,
    dir: &Path,
    phone: bool,
    trace: &mut Vec<Value>,
) -> Result<(), String> {
    let mut baseline = None;
    prove_rest_tail(
        trace,
        phone,
        viewport.width as f64,
        viewport.height as f64,
        |step, trace| {
            match step {
                RestTailStep::Clock(paused) => {
                    clock(checkpoint, paused, trace)?;
                    return Ok(Value::Null);
                }
                RestTailStep::FocusRest => {
                    action(checkpoint, "rest", "utility", phone)?;
                }
                RestTailStep::Enter => {
                    checkpoint.press_key("Enter")?;
                    return Ok(Value::Null);
                }
                RestTailStep::Reply => checkpoint.wait_for_frame()?,
                RestTailStep::FocusCast => {
                    action(checkpoint, CAST, "spells", phone)?;
                }
                RestTailStep::RecoveredPng => {
                    png(checkpoint, viewport, dir, "caster-rest-recovered.png")?
                }
                RestTailStep::LogFocus => {
                    let before = baseline.as_ref().ok_or("missing read-only Rest baseline")?;
                    let mut seen = HashSet::new();
                    for _ in 0..100 {
                        let value = record_observation(
                            checkpoint,
                            trace,
                            "rest-Log-focus-raw-before-decode",
                        )?;
                        rest_readonly(before, &value, "rest-Log-focus-before-gate", trace)?;
                        if rest_log_focused(&value)? {
                            return Ok(value);
                        }
                        let entity = value["a11y"]["focused_entity"].clone();
                        if let Some(id) = entity.as_str()
                            && !seen.insert(id.to_owned())
                        {
                            return Err("real Log absent from complete focus cycle".into());
                        }
                        checkpoint.press_key("ArrowRight")?;
                        let mut moved = false;
                        for frame in 0..FOCUS_SETTLE_MAX_FRAMES {
                            checkpoint.wait_for_frame()?;
                            let value = record_observation(
                                checkpoint,
                                trace,
                                &format!("rest-Log-focus-frame-{frame}-raw-before-decode"),
                            )?;
                            rest_readonly(
                                before,
                                &value,
                                "rest-Log-focus-frame-before-gate",
                                trace,
                            )?;
                            if value["a11y"]["focused_entity"] != entity {
                                moved = true;
                                break;
                            }
                        }
                        if !moved {
                            return Err("real ArrowRight failed to move Log focus".into());
                        }
                        // Allow only ordinary UI focus/outline layout settling;
                        // every frame must ALREADY have the correct game core.
                        for frame in 0..3 {
                            checkpoint.wait_for_frame()?;
                            let value = record_observation(
                                checkpoint,
                                trace,
                                &format!("rest-Log-outline-frame-{frame}-raw-before-decode"),
                            )?;
                            rest_readonly(before, &value, "rest-Log-outline-before-gate", trace)?;
                        }
                    }
                    return Err("real Log focus cycle exceeded existing100 bound".into());
                }
                RestTailStep::BottomPng | RestTailStep::HomePng | RestTailStep::EndPng => {
                    if step != RestTailStep::BottomPng {
                        checkpoint.press_key(if step == RestTailStep::HomePng {
                            "Home"
                        } else {
                            "End"
                        })?;
                    }
                    // UI layout only. Inspect EVERY frame before permitting further
                    // work: never wait for a healed motion/game state.
                    for frame in 0..3 {
                        checkpoint.wait_for_frame()?;
                        let value = record_observation(
                            checkpoint,
                            trace,
                            &format!("rest-{step:?}-UI-frame-{frame}-raw-before-decode"),
                        )?;
                        rest_readonly(
                            baseline.as_ref().ok_or("missing read-only baseline")?,
                            &value,
                            "rest-Log-UI-before-gate",
                            trace,
                        )?;
                        if !rest_log_focused(&value)? {
                            return Err("read-only Log lost actual focus".into());
                        }
                    }
                    let name = match step {
                        RestTailStep::BottomPng => "caster-rest-log-bottom.png",
                        RestTailStep::HomePng => "caster-rest-log-home.png",
                        _ => "caster-rest-log-end.png",
                    };
                    png(checkpoint, viewport, dir, name)?;
                }
                RestTailStep::Depleted | RestTailStep::Baseline => {}
            }
            let value = record_observation(
                checkpoint,
                trace,
                &format!("rest-{step:?}-raw-before-decode"),
            )?;
            if step == RestTailStep::Baseline {
                baseline = Some(value.clone());
            }
            Ok(value)
        },
    )?;
    Ok(())
}

#[derive(Debug, Clone, Copy)]
enum DepletedCaptureStep {
    Clock(bool),
    Before,
    Enter,
    Sample(usize),
    PostPng,
}

fn core_differences(before: &Value, after: &Value, path: &str, out: &mut Vec<Value>) {
    match (before, after) {
        (Value::Object(a), Value::Object(b)) => {
            let keys: std::collections::BTreeSet<_> = a.keys().chain(b.keys()).collect();
            for key in keys {
                core_differences(
                    a.get(key).unwrap_or(&Value::Null),
                    b.get(key).unwrap_or(&Value::Null),
                    &format!("{path}/{key}"),
                    out,
                );
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            for index in 0..a.len().max(b.len()) {
                core_differences(
                    a.get(index).unwrap_or(&Value::Null),
                    b.get(index).unwrap_or(&Value::Null),
                    &format!("{path}/{index}"),
                    out,
                );
            }
        }
        _ if before != after => out.push(json!({"field":path,"before":before,"after":after})),
        _ => {}
    }
}
fn depleted_baseline(value: &Value, phone: bool, width: f64, height: f64) -> Result<(), String> {
    assert_membership(value, phone, width, height)?;
    if !ready(value)
        || value["save"]["current_mana"] != 0
        || value["palette"]["focus"]["focused_is_disabled"] != true
        || !value["palette"]["focus"]["focused_reason_text"]
            .as_str()
            .is_some_and(|s| s.to_lowercase().contains("man"))
    {
        return Err(format!(
            "depleted capture requires stable READY mana0 and focused mana-disabled Cast, not busy-disable: {value}"
        ));
    }
    unchanged_motion(value, value)
}
fn depleted_sample(
    before: &Value,
    after: &Value,
    phase: &str,
    trace: &mut Vec<Value>,
) -> Result<(), String> {
    let a = core(before);
    let b = core(after);
    let mut delta = Vec::new();
    core_differences(&a, &b, "", &mut delta);
    trace.push(json!({"phase":phase,"before_core":a,"after_core":b,"field_differences":delta,"observation":after}));
    unchanged_motion(before, after)?;
    if a != b {
        return Err(format!(
            "{phase}: disabled depleted Cast full core changed; field differences={delta:?}"
        ));
    }
    Ok(())
}
fn prove_depleted_capture(
    trace: &mut Vec<Value>,
    phone: bool,
    width: f64,
    height: f64,
    mut step: impl FnMut(DepletedCaptureStep, &mut Vec<Value>) -> Result<Value, String>,
) -> Result<Value, String> {
    // The full motion core is intentionally retained. This rejection capture
    // uses the EXISTING pause control, not a waiver for live ambient drift.
    let mut phase = "depleted-clock-pause".to_owned();
    let result = (|| {
        step(DepletedCaptureStep::Clock(true), trace)?;
        phase = "depleted-before".into();
        let before = step(DepletedCaptureStep::Before, trace)?;
        trace.push(json!({"phase":"depleted-before-validation","observation":before}));
        depleted_baseline(&before, phone, width, height)?;
        phase = "depleted-real-Enter".into();
        step(DepletedCaptureStep::Enter, trace)?;
        for frame in 1..=8 {
            phase = format!("depleted-held-{frame}");
            let after = step(DepletedCaptureStep::Sample(frame), trace)?;
            depleted_sample(&before, &after, &phase, trace)?;
        }
        phase = "depleted-post-PNG".into();
        let after = step(DepletedCaptureStep::PostPng, trace)?;
        depleted_sample(&before, &after, &phase, trace)?;
        Ok(after)
    })();
    if let Err(error) = &result {
        trace.push(json!({"phase":"depleted-capture-fatal","failed_phase":phase,"error":error}));
    }
    let cleanup = step(DepletedCaptureStep::Clock(false), trace);
    if let Err(error) = &cleanup {
        trace.push(json!({"phase":"depleted-capture-fatal","failed_phase":"depleted-clock-false-cleanup","error":error}));
    }
    match (result, cleanup) {
        (Err(error), Err(cleanup)) => Err(format!(
            "{error}; existing false cleanup ALSO failed:{cleanup}"
        )),
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error),
        (Ok(after), Ok(_)) => Ok(after),
    }
}

#[derive(Debug, Clone, Copy, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
enum ActualA11yStatus {
    Supported,
    UnsupportedPlatform,
    Error,
}
#[derive(Debug, serde::Serialize)]
struct ActualA11yReport {
    status: ActualA11yStatus,
    target: String,
    adapter: String,
    reason: String,
    configuration: Value,
    follow_up: &'static str,
    native_engine_tree: &'static str,
}
const WEB_TARGET: &str = "wasm32-unknown-unknown";
const LOCK_HASH: &str = "1f7dc248349fd82e43a179c267d44bfe341941d6ee0d9067c96c7fa1243e7450";
const CARGO_HASH: &str = "1cb094582d55d69ada8465afec969b710bb78fea4be1970e3a359ac2315095bb";
const HTML_HASH: &str = "1e039fcebd66bf71e2db8346c6da86100b8120626a5619a23433596179230520";
fn actual_report(status: ActualA11yStatus, target: &str, reason: String) -> ActualA11yReport {
    ActualA11yReport {
        status,
        target: target.into(),
        adapter: if status == ActualA11yStatus::UnsupportedPlatform {
            "accesskit_winit 0.32.2 / null.rs (audited exact configuration only)"
        } else {
            "unverified configuration; never infer null adapter"
        }
        .into(),
        reason,
        configuration: Value::Null,
        follow_up: "https://github.com/lihor-hub/romanian-folk-fight/issues/428",
        native_engine_tree: "SEPARATE generated AccessKit-tree evidence; NOT browser or native OS-adapter execution",
    }
}
fn validate_actual_dom_probe(value: &Value) -> Result<(), String> {
    if !value["url"].is_string() {
        return Err("actual DOM url must be a string".into());
    }
    let nodes = value["nodes"]
        .as_array()
        .ok_or("actual DOM nodes must be an array")?;
    for (index, node) in nodes.iter().enumerate() {
        let fields = node
            .as_object()
            .ok_or_else(|| format!("actual DOM node{index} must be an object"))?;
        for key in ["tag", "text"] {
            if !fields.get(key).is_some_and(Value::is_string) {
                return Err(format!(
                    "actual DOM node{index}.{key} must be a present string"
                ));
            }
        }
        for key in ["role", "name", "readonly", "description"] {
            match fields.get(key) {
                Some(value) if value.is_string() || value.is_null() => {}
                _ => {
                    return Err(format!(
                        "actual DOM node{index}.{key} must be PRESENT string or null (getAttribute contract)"
                    ));
                }
            }
        }
    }
    Ok(())
}
fn classify_actual_probe(
    raw: Result<&str, String>,
    lock: &str,
    cargo: &str,
    html: &str,
    target: &str,
) -> ActualA11yReport {
    let config = json!({"cargo_lock_blake3":blake3::hash(lock.as_bytes()).to_hex().to_string(),"cargo_toml_blake3":blake3::hash(cargo.as_bytes()).to_hex().to_string(),"index_html_blake3":blake3::hash(html.as_bytes()).to_hex().to_string(),"target":target,"basis":"exact locked graph/project config; validated web bundle release/review target recipe"});
    let error = |reason| {
        let mut report = actual_report(ActualA11yStatus::Error, target, reason);
        report.configuration = config.clone();
        report
    };
    let raw = match raw {
        Ok(raw) => raw,
        Err(reason) => return error(format!("actual probe error: {reason}")),
    };
    let value: Value = match serde_json::from_str(raw) {
        Ok(value) => value,
        Err(reason) => return error(format!("actual raw probe decode error: {reason}")),
    };
    if let Err(reason) = validate_actual_dom_probe(&value) {
        return error(format!("unexpected actual DOM probe schema: {reason}"));
    }
    if target != WEB_TARGET
        || blake3::hash(lock.as_bytes()).to_hex().as_str() != LOCK_HASH
        || blake3::hash(cargo.as_bytes()).to_hex().as_str() != CARGO_HASH
        || blake3::hash(html.as_bytes()).to_hex().as_str() != HTML_HASH
    {
        return error("unknown/changed target or locked adapter/project configuration; re-audit required, NOT unsupported fallback".into());
    }
    let parsed: toml::Value = match toml::from_str(lock) {
        Ok(value) => value,
        Err(reason) => return error(format!("locked graph parse error: {reason}")),
    };
    let Some(packages) = parsed["package"].as_array() else {
        return error("missing locked packages".into());
    };
    if !packages.iter().any(|package| {
        package["name"].as_str() == Some("accesskit_winit")
            && package["version"].as_str() == Some("0.32.2")
    }) || packages
        .iter()
        .any(|package| package["name"].as_str() == Some("accesskit_web"))
    {
        return error("audited adapter package configuration mismatch".into());
    }
    let mut report=actual_report(ActualA11yStatus::UnsupportedPlatform,target,"Audited locked WASM selects accesskit_winit platform_impl/null.rs: activation handlers discarded, update_if_active/process_event no-op. Actual empty/unrelated DOM is retained RAW, NOT semantic PASS. No web adapter/DOM projection added; #143 accessibility acceptance remains OPEN.".into());
    report.configuration = config;
    report
}
fn capture_actual_a11y(
    checkpoint: &Checkpoint,
    dir: &Path,
    phone: bool,
) -> Result<ActualA11yReport, String> {
    // Existing actual DOM read ONLY. No generated semantics from review facts.
    let raw=checkpoint.eval_string("JSON.stringify({url:location.href,nodes:[...document.querySelectorAll('[role],[aria-label],[aria-readonly]')].map(n=>({tag:n.tagName,role:n.getAttribute('role'),name:n.getAttribute('aria-label'),readonly:n.getAttribute('aria-readonly'),description:n.getAttribute('aria-description'),text:n.textContent}))})").and_then(|value|value.ok_or_else(||"actual DOM query returned no string".into()));
    let retained = match &raw {
        Ok(value) => value.clone(),
        Err(reason) => format!("ACTUAL PROBE ERROR (no available raw tree): {reason}"),
    };
    artifacts::write_artifact(dir, "caster-actual-accessibility-RAW.txt", retained)
        .map_err(|error| error.to_string())?;
    // Raw evidence persisted BEFORE parsing, config reads or classification.
    let root = super::super::workspace_root();
    let files = ["Cargo.lock", "Cargo.toml", "index.html"].map(|name| {
        std::fs::read_to_string(root.join(name))
            .map_err(|error| format!("reading actual {name}: {error}"))
    });
    let mut report = match files {
        [Ok(lock), Ok(cargo), Ok(html)] => classify_actual_probe(
            raw.as_deref().map_err(Clone::clone),
            &lock,
            &cargo,
            &html,
            WEB_TARGET,
        ),
        files => actual_report(
            ActualA11yStatus::Error,
            WEB_TARGET,
            format!("cannot verify actual locked configuration: {files:?}"),
        ),
    };
    if report.status == ActualA11yStatus::Supported {
        // No currently supported web configuration is allow-listed. Keep this
        // actual-AX validator strict for any explicitly reviewed future surface.
        if let Err(reason) = raw
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|raw| serde_json::from_str(raw).map_err(|error| error.to_string()))
            .and_then(|tree| validate_supported_ax(&tree, phone))
        {
            report = actual_report(ActualA11yStatus::Error, WEB_TARGET, reason);
        }
    }
    artifacts::write_artifact(
        dir,
        "caster-actual-accessibility-status.json",
        serde_json::to_vec_pretty(&report).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())?;
    match report.status {
        ActualA11yStatus::Error => Err(report.reason),
        ActualA11yStatus::UnsupportedPlatform => {
            eprintln!(
                "#181 actual WEB accessibility UNSUPPORTED (NOT PASS); native engine tree separate; {}",
                report.follow_up
            );
            Ok(report)
        }
        ActualA11yStatus::Supported => Ok(report),
    }
}
fn validate_supported_ax(raw: &Value, phone: bool) -> Result<(), String> {
    // CDP Accessibility.getFullAXTree wire contract; NOT the DOM attribute
    // query above, NOT review telemetry. Manual unit specimens are labeled.
    let nodes = raw["nodes"]
        .as_array()
        .filter(|nodes| !nodes.is_empty())
        .ok_or("empty/missing actual supported AX tree")?;
    let role = |node: &Value| node["role"]["value"].as_str().map(str::to_owned);
    let named = |node: &Value, name: &str| node["name"]["value"] == name;
    if nodes
        .iter()
        .filter(|node| role(node).as_deref() == Some("button") && named(node, "Descântec de foc"))
        .count()
        != 1
    {
        return Err("actual caster button missing/duplicated in supported AX tree".into());
    }
    if !phone {
        return Ok(());
    }
    if nodes
        .iter()
        .filter(|node| role(node).as_deref() == Some("button") && named(node, "Vrăji"))
        .count()
        != 1
    {
        return Err("actual phone Spells category missing/duplicated".into());
    }
    let logs = nodes
        .iter()
        .filter(|node| role(node).as_deref() == Some("log"))
        .collect::<Vec<_>>();
    if logs.len() != 1 {
        return Err("supported phone requires exactly one actual Log".into());
    }
    let log = logs[0];
    let instructions = "Jurnal numai pentru citire. PageUp și PageDown derulează; Home la început, End la final. Tab iese din jurnal.";
    if !named(log, "Jurnalul luptei")
        || log["description"]["value"] != instructions
        || !log["properties"].as_array().is_some_and(|properties| {
            properties.iter().any(|property| {
                property["name"] == "readonly" && property["value"]["value"] == true
            })
        })
    {
        return Err("actual Log role/name/instructions/read-only contract missing".into());
    }
    let mut pending = log["childIds"]
        .as_array()
        .ok_or("actual Log has no content hierarchy")?
        .clone();
    let mut visited = HashSet::new();
    let mut text = Vec::new();
    while let Some(id) = pending.pop() {
        let id = id.as_str().ok_or("invalid AX child ID")?;
        if !visited.insert(id.to_owned()) {
            return Err("duplicate/cyclic actual Log content".into());
        }
        let matches = nodes
            .iter()
            .filter(|node| node["nodeId"] == id)
            .collect::<Vec<_>>();
        if matches.len() != 1 {
            return Err("missing/duplicate actual AX node ID".into());
        }
        let node = matches[0];
        if role(node).as_deref() == Some("StaticText") {
            text.push(
                node["name"]["value"]
                    .as_str()
                    .filter(|text| !text.trim().is_empty())
                    .ok_or("empty actual Log content")?
                    .to_owned(),
            );
        }
        if let Some(children) = node["childIds"].as_array() {
            pending.extend(children.clone());
        }
    }
    if text.len() != 1
        || nodes
            .iter()
            .filter(|node| role(node).as_deref() == Some("StaticText") && named(node, &text[0]))
            .count()
            != 1
    {
        return Err(
            "actual Log requires one content projection/announcement, not duplicate text".into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caster_read_protocol_uses_actual_query_string_encoding_and_captured_browser_observation() {
        // Locks the actual script used by raw_observation, not a mock object
        // return that would conceal Checkpoint's documented string contract.
        assert!(OBSERVATION_SCRIPT.starts_with("JSON.stringify({"));
        assert!(OBSERVATION_SCRIPT.ends_with("})"));
        for key in [
            "rff_review_screen_v1",
            "rff_review_palette_v1",
            "rff_review_a11y_v1",
            "rff_save_v1",
        ] {
            assert!(OBSERVATION_SCRIPT.contains(key));
        }
        let captured = include_str!("../../../tests/fixtures/caster-legacy-observation.json");
        let value = decode_observation(captured).unwrap();
        assert_eq!(value["screen"], "Fight");
        assert_eq!(value["save"]["attrs"]["magie"], 0);
        assert_eq!(value["save"]["attrs"]["carisma"], 2);
        assert!(ready(&value)); // Actual desktop legacy fixture endpoint, not phone170.
        assert_eq!(core(&value)["turn"], PLAYER);
    }

    #[test]
    fn caster_read_decode_failure_retains_the_original_available_raw_string() {
        let raw = "{truncated actual read";
        let error = decode_observation(raw).unwrap_err();
        assert!(error.contains(raw));
        assert!(error.contains("ORIGINAL raw string"));
    }
}
