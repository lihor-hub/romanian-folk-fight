//! Last-only phone proof: real Rest/replies, real Settings keyboard toggle,
//! then a reduced-motion endpoint while the existing virtual clock is held.
//! No new bridge fields/setters; HP/stamina exactness belongs to native ECS.
use super::*;
use serde_json::{Value, json};

#[derive(serde::Deserialize, Debug, Clone, PartialEq)]
struct Combat {
    owner_checkpoint: String,
    rng_word_pos: String,
    next_roll: u32,
    turn: String,
    presentation_busy: bool,
}
#[derive(serde::Deserialize, Debug, Clone, PartialEq)]
struct Motion {
    player_x: f32,
    player_staged_x: f32,
    enemy_x: f32,
    enemy_staged_x: f32,
}
fn observe(checkpoint: &Checkpoint) -> Result<Value, String> {
    let script = "JSON.stringify({palette:JSON.parse(localStorage.getItem('rff_review_palette_v1')),motion:JSON.parse(localStorage.getItem('rff_review_motion_v1')),a11y:JSON.parse(localStorage.getItem('rff_review_a11y_v1')),settings:JSON.parse(localStorage.getItem('rff_settings_v1'))})";
    let raw = checkpoint
        .eval_string(script)?
        .ok_or("missing existing review observations")?;
    serde_json::from_str(&raw).map_err(|e| e.to_string())
}
fn combat(value: &Value) -> Result<Combat, String> {
    serde_json::from_value(value["palette"]["effects"].clone()).map_err(|e| e.to_string())
}
fn motion(value: &Value) -> Result<Motion, String> {
    serde_json::from_value(value["motion"].clone()).map_err(|e| e.to_string())
}
fn settle(checkpoint: &Checkpoint) -> Result<(), String> {
    for _ in 0..4 {
        checkpoint.wait_for_frame()?;
    }
    Ok(())
}
fn open_category(checkpoint: &Checkpoint, category: &str) -> Result<(), String> {
    let open = read_palette(checkpoint)?
        .and_then(|p| p.phone)
        .and_then(|p| p.open_category);
    if open.as_deref() != Some(category) {
        send_command(
            checkpoint,
            json!({"cmd":"pressActionCategory","category":category}),
        )?;
    }
    wait_for_open_category(checkpoint, category)?;
    Ok(())
}
fn focus_action(checkpoint: &Checkpoint, id: &str) -> Result<(), String> {
    for _ in 0..24 {
        if read_palette(checkpoint)?
            .and_then(|p| p.focus)
            .is_some_and(|f| f.focused_id == id && !f.focused_is_category && f.focus_marker_visible)
        {
            return Ok(());
        }
        checkpoint.press_key("ArrowRight")?;
        settle(checkpoint)?;
    }
    Err(format!("real keyboard never focused action {id}"))
}
fn focus_label(checkpoint: &Checkpoint, label: &str) -> Result<(), String> {
    for _ in 0..32 {
        let value = observe(checkpoint)?;
        if value["a11y"]["focused_label"] == label && value["a11y"]["focus_marker_visible"] == true
        {
            return Ok(());
        }
        checkpoint.press_key("ArrowRight")?;
        settle(checkpoint)?;
    }
    Err(format!(
        "real keyboard never focused visible label {label:?}"
    ))
}
fn enter(checkpoint: &Checkpoint) -> Result<(), String> {
    checkpoint.press_key("Enter")?;
    settle(checkpoint)
}
fn same_duel(before: &Value, after: &Value) -> Result<(), String> {
    if combat(before)? != combat(after)? || motion(before)? != motion(after)? {
        return Err("settings/focus/capture changed owner/RNG/turn/presentation/world or rendered positions".into());
    }
    Ok(())
}
fn validate_endpoint(before: &Value, after: &Value) -> Result<(), String> {
    let (a, b) = (combat(before)?, combat(after)?);
    let (from, to) = (motion(before)?, motion(after)?);
    let near = |a: f32, b: f32| a.is_finite() && b.is_finite() && (a - b).abs() < 0.02;
    if a.turn != "Player"
        || a.presentation_busy
        || b.turn != "Enemy"
        || !b.presentation_busy
        || a.rng_word_pos != b.rng_word_pos
        || a.next_roll != b.next_roll
        || !near(from.player_x, from.player_staged_x)
        || !near(from.enemy_x, from.enemy_staged_x)
        || !near(to.player_staged_x, from.player_staged_x)
        || !near(to.player_x, from.player_x)
        || !near(to.enemy_staged_x, from.enemy_staged_x + 110.0)
        || !near(to.enemy_x, to.enemy_staged_x)
        || to.enemy_staged_x - to.player_staged_x < 140.0
    {
        return Err(format!(
            "invalid reduced-motion actual/staged endpoint or held reply/RNG: {a:?}/{b:?}/{from:?}/{to:?}"
        ));
    }
    Ok(())
}

pub(super) fn exercise(
    checkpoint: &Checkpoint,
    viewport: &ViewportSpec,
    dir: &std::path::Path,
) -> Result<(), String> {
    if viewport.name != "phone" {
        return Ok(());
    }
    let mut chronology = Vec::new();
    let result = exercise_phone(checkpoint, viewport, dir, &mut chronology);
    // Retain preparation/settings/first endpoint evidence even on failure.
    let saved = serde_json::to_vec_pretty(&chronology)
        .map_err(|e| e.to_string())
        .and_then(|bytes| {
            artifacts::write_artifact(dir, "shove-chronology.json", bytes)
                .map_err(|e| e.to_string())
        });
    result.and(saved.map(|_| ()))
}

fn exercise_phone(
    checkpoint: &Checkpoint,
    viewport: &ViewportSpec,
    dir: &std::path::Path,
    chronology: &mut Vec<Value>,
) -> Result<(), String> {
    // #130 and #162 already captured and validated in this very session.
    // No reseed, fixture reset, RNG search, or manual effect removal.
    let initial = observe(checkpoint)?;
    let initial_state = combat(&initial)?;
    if initial_state.turn != "Player" || initial_state.presentation_busy {
        return Err("preparation did not start at quiescent player turn".into());
    }
    chronology.push(json!({"phase":"after-original-130-162","observation":initial}));
    for round in 1..=3 {
        open_category(checkpoint, "utility")?;
        focus_action(checkpoint, "rest")?;
        let before = observe(checkpoint)?;
        checkpoint.press_key("Enter")?;
        let start = Instant::now();
        let mut accepted = false;
        let mut completed = None;
        for _ in 0..240 {
            if start.elapsed() > Duration::from_secs(12) {
                break;
            }
            checkpoint.wait_for_frame()?;
            let current = observe(checkpoint)?;
            let state = combat(&current)?;
            if !accepted && state.turn == "Enemy" && state.presentation_busy {
                accepted = true;
                chronology
                    .push(json!({"phase":"rest-accepted","round":round,"observation":current}));
            }
            if accepted && state.turn == "Player" && !state.presentation_busy {
                completed = Some(current);
                break;
            }
        }
        let after =
            completed.ok_or_else(|| format!("real Rest/reply {round} did not finish normally"))?;
        let expected = if round == 1 {
            "Imobilizat · 2 acțiuni"
        } else {
            "Imobilizat · 1 acțiune"
        };
        let texts = after["palette"]["effects"]["texts"]
            .as_array()
            .ok_or("missing actual effect text facts")?;
        if round < 3
            && !texts
                .iter()
                .any(|t| t["side"] == "Player" && t["text"] == expected)
        {
            return Err(format!(
                "Rest{round} did not advance movement lock through its owner"
            ));
        }
        let enemy_expected = if round == 1 {
            "Avânt · 2 acțiuni"
        } else {
            "Avânt · 1 acțiune"
        };
        if round < 3
            && !texts
                .iter()
                .any(|t| t["side"] == "Enemy" && t["text"] == enemy_expected)
        {
            return Err(format!(
                "normal enemy reply{round} did not advance its own buff"
            ));
        }
        if round == 3
            && texts.iter().any(|t| {
                t["text"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("Imobilizat") || s.starts_with("Avânt"))
            })
        {
            return Err(
                "three real Rest/reply pairs did not expire movement lock and enemy buff".into(),
            );
        }
        chronology.push(json!({"phase":"normal-enemy-reply-completed","round":round,"before":before,"after":after}));
    }
    send_command(checkpoint, json!({"cmd":"setTimePaused","paused":true}))?;
    settle(checkpoint)?;
    let before_settings = observe(checkpoint)?;
    checkpoint.press_key("Escape")?;
    settle(checkpoint)?;
    focus_label(checkpoint, "Setări")?;
    enter(checkpoint)?;
    focus_label(checkpoint, "Mișcare redusă: Oprit")?;
    chronology
        .push(json!({"phase":"real-settings-before-toggle","observation":observe(checkpoint)?}));
    enter(checkpoint)?;
    focus_label(checkpoint, "Mișcare redusă: Pornit")?;
    let toggled = observe(checkpoint)?;
    if toggled["settings"]["reduced_motion"] != true {
        return Err("real settings toggle was not persisted".into());
    }
    same_duel(&before_settings, &toggled)?;
    chronology.push(json!({"phase":"real-settings-persisted-on","observation":toggled}));
    focus_label(checkpoint, "Înapoi")?;
    enter(checkpoint)?;
    focus_label(checkpoint, "Continuă lupta")?;
    enter(checkpoint)?;
    // Resume legitimately unpauses virtual time; restore the EXISTING hold.
    send_command(checkpoint, json!({"cmd":"setTimePaused","paused":true}))?;
    settle(checkpoint)?;
    let after_settings = observe(checkpoint)?;
    same_duel(&before_settings, &after_settings)?;
    open_category(checkpoint, "defense")?;
    focus_action(checkpoint, "imbrancire")?;
    let before = observe(checkpoint)?;
    let focus = &before["palette"]["focus"];
    if focus["focused_is_disabled"] != false
        || focus["focused_reason_text"] != "-8 stamina"
        || before["palette"]["button_count"] != 2
        || before["palette"]["phone"]["open_action_ids"] != json!(["block", "imbrancire"])
    {
        return Err("shove not legal/visible at actual cost8 in two-row Defense".into());
    }
    same_duel(&after_settings, &before)?;
    let png = checkpoint.screenshot_png(viewport.width, viewport.height)?;
    artifacts::write_artifact(dir, "shove-reduced-motion-before.png", png)
        .map_err(|e| e.to_string())?;
    same_duel(&before, &observe(checkpoint)?)?;
    checkpoint.press_key("Enter")?;
    let mut first = None;
    for _ in 0..FOCUS_SETTLE_MAX_FRAMES {
        checkpoint.wait_for_frame()?;
        let current = observe(checkpoint)?;
        if combat(&current)?.presentation_busy {
            first = Some(current);
            break;
        }
    }
    let first = first.ok_or("shove never reached accepted held presentation")?;
    validate_endpoint(&before, &first)?;
    chronology.push(
        json!({"phase":"first-observed-accepted-reduced-motion-endpoint","observation":first}),
    );
    for frame in 1..=8 {
        checkpoint.wait_for_frame()?;
        let held = observe(checkpoint)?;
        validate_endpoint(&before, &held)?;
        chronology.push(json!({"phase":"held-no-enemy-reply","frame":frame,"observation":held}));
    }
    let png = checkpoint.screenshot_png(viewport.width, viewport.height)?;
    artifacts::write_artifact(dir, "shove-reduced-motion-after.png", png)
        .map_err(|e| e.to_string())?;
    let after = observe(checkpoint)?;
    validate_endpoint(&before, &after)?;
    artifacts::write_artifact(
        dir,
        "shove-reduced-motion-facts.json",
        serde_json::to_vec_pretty(&json!({"before":before,"after":after,"chronology":chronology}))
            .map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    artifacts::write_artifact(dir,"shove-reduced-motion-notes.log","Reduced-motion endpoint proof, NOT normal450ms browser animation. Actual root TransformX and authoritative staged worldX read from existing motion facts. Existing virtual-clock hold retains Enemy/busy/RNG across8frames/captures. Exact HPsame/cost8/canonical450+500ms timer0 are native ECS evidence, NOT browser pool/timer telemetry. Before cost text−8 and pool PNGs require parent raster review. Three real Rest actions and ordinary replies expired movement lock; real Settings keyboard toggle persisted. No seed/reset/search/new clock semantics or baseline acceptance.\n").map_err(|e|e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(after: bool) -> Value {
        json!({"palette":{"effects":{"owner_checkpoint":"owner","rng_word_pos":"17","next_roll":42,"turn":if after {"Enemy"} else {"Player"},"presentation_busy":after}},
            "motion":{"player_x":-30.,"player_staged_x":-30.,"enemy_x":if after {220.} else {110.},"enemy_staged_x":if after {220.} else {110.}}})
    }
    #[test]
    fn shove_validator_requires_actual_transform_not_only_staged_and_no_rng_reply() {
        let before = fixture(false);
        let after = fixture(true);
        assert!(validate_endpoint(&before, &after).is_ok());
        for defect in 0..5 {
            let mut bad = after.clone();
            match defect {
                0 => bad["motion"]["enemy_x"] = json!(110.),
                1 => bad["motion"]["player_x"] = json!(-29.),
                2 => bad["palette"]["effects"]["rng_word_pos"] = json!("18"),
                3 => bad["palette"]["effects"]["presentation_busy"] = json!(false),
                _ => bad["palette"]["effects"]["turn"] = json!("Player"),
            }
            assert!(validate_endpoint(&before, &bad).is_err());
        }
    }
}
