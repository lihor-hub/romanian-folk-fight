//! LAST same-session phone continuation: release #169's pending reply, real
//! Special/taunt keyboard action, first accepted owner/RNG endpoint + visible
//! canonical summary. Existing facts/clock only; native proves exact pools,
//! expiry and one probability sample (NOT a promised raw RNG-word delta).
use super::*;
use serde_json::{Value, json};

const PLAYER_TURN: &str = "CombatTurn { side: Player, over: false }";
const ENEMY_TURN: &str = "CombatTurn { side: Enemy, over: false }";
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
#[derive(serde::Deserialize, Debug, Clone)]
struct Rect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}
impl Rect {
    fn valid(&self) -> bool {
        [self.x, self.y, self.width, self.height]
            .into_iter()
            .all(f32::is_finite)
            && self.width > 0.
            && self.height > 0.
    }
    fn contains(&self, other: &Self) -> bool {
        self.valid()
            && other.valid()
            && other.x >= self.x - 0.5
            && other.y >= self.y - 0.5
            && other.x + other.width <= self.x + self.width + 0.5
            && other.y + other.height <= self.y + self.height + 0.5
    }
    fn overlaps(&self, other: &Self) -> bool {
        self.x < other.x + other.width
            && self.x + self.width > other.x
            && self.y < other.y + other.height
            && self.y + self.height > other.y
    }
}
fn observe(checkpoint: &Checkpoint) -> Result<Value, String> {
    let raw=checkpoint.eval_string("JSON.stringify({palette:JSON.parse(localStorage.getItem('rff_review_palette_v1')),motion:JSON.parse(localStorage.getItem('rff_review_motion_v1')),a11y:JSON.parse(localStorage.getItem('rff_review_a11y_v1')),settings:JSON.parse(localStorage.getItem('rff_settings_v1'))})")?.ok_or("missing existing observations")?;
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
fn same_duel(a: &Value, b: &Value) -> Result<(), String> {
    if combat(a)? != combat(b)? || motion(a)? != motion(b)? {
        return Err("held navigation/capture changed owner/RNG/turn/presentation/actual or staged positions".into());
    }
    Ok(())
}
fn record_initial(initial: &Value, chronology: &mut Vec<Value>) -> Result<(), String> {
    // Raw FIRST observation survives even schema/quiescence/preparation errors.
    chronology.push(json!({"phase":"after-original-normal-130-162-169","observation":initial}));
    let state = combat(initial)?;
    if state.turn != ENEMY_TURN
        || !state.presentation_busy
        || initial["settings"]["reduced_motion"] != true
    {
        return Err(format!(
            "170 must start at169's real held Enemy/busy reduced-motion endpoint: {state:?}"
        ));
    }
    Ok(())
}
fn save_chronology(dir: &std::path::Path, chronology: &[Value]) -> Result<(), String> {
    artifacts::write_artifact(
        dir,
        "taunt-chronology.json",
        serde_json::to_vec_pretty(chronology).map_err(|e| e.to_string())?,
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}
fn focus(checkpoint: &Checkpoint, id: &str, category: bool) -> Result<(), String> {
    for _ in 0..24 {
        if read_palette(checkpoint)?
            .and_then(|p| p.focus)
            .is_some_and(|f| {
                f.focused_id == id && f.focused_is_category == category && f.focus_marker_visible
            })
        {
            return Ok(());
        }
        checkpoint.press_key("ArrowRight")?;
        settle(checkpoint)?;
    }
    Err(format!(
        "real keyboard never focused {id} category={category}"
    ))
}
fn validate_ready(before: &Value) -> Result<(), String> {
    let state = combat(before)?;
    let p = &before["palette"];
    let phone = &p["phone"];
    let f = &p["focus"];
    if state.turn != PLAYER_TURN
        || state.presentation_busy
        || before["settings"]["reduced_motion"] != true
        || p["button_count"] != 1
        || phone["visible_category_count"] != 5
        || phone["open_category"] != "special"
        || phone["open_action_ids"] != json!(["batjocura"])
        || f["focused_id"] != "batjocura"
        || f["focused_is_category"] != false
        || f["focused_is_disabled"] != false
        || f["focus_marker_visible"] != true
        || f["focused_reason_text"] != "11% · -5 stamina"
        || phone["fits_in_window"] != true
        || !phone["min_target_size"]
            .as_f64()
            .is_some_and(|n| n.is_finite() && n >= 44.)
        || phone["overlaps_status_panels"] != false
        || phone["overlaps_fighter_region"] != false
        || phone["overlaps_log_panel"] != false
    {
        return Err("actual Special/taunt must be sole visible legal11%/cost5 action in five-category phone bar, keyboard marked, min44 and no overlaps".into());
    }
    let targets: Vec<Rect> =
        serde_json::from_value(phone["targets"].clone()).map_err(|e| e.to_string())?;
    let layout = &p["effects"]["layout"];
    let window: Rect =
        serde_json::from_value(layout["window"].clone()).map_err(|e| e.to_string())?;
    let palette: Rect =
        serde_json::from_value(layout["palette"].clone()).map_err(|e| e.to_string())?;
    if targets.len() != 6 {
        return Err("Special requires one action + all five category targets".into());
    }
    for (i, target) in targets.iter().enumerate() {
        if !window.contains(target)
            || !palette.contains(target)
            || target.width.min(target.height) < 44.
            || targets
                .iter()
                .skip(i + 1)
                .any(|other| target.overlaps(other))
        {
            return Err("actual taunt/category target clipped, small or overlapping".into());
        }
    }
    Ok(())
}
// Preserve the existing opaque state entries byte-for-byte and require the
// one canonical appended EffectState, rather than substring-matching a label.
// This continuation has no old Player effects: #169 already proved that via
// three completed own actions. If that chronology changes, fail, don't reset.
fn expected_owner(before: &str, recipient: &str) -> Result<(String, u64), String> {
    let body = before
        .strip_prefix("EffectCheckpoint { sequence: ")
        .and_then(|s| s.strip_suffix("] }"))
        .ok_or("invalid existing owner checkpoint Debug wire")?;
    let (sequence, old) = body
        .split_once(", instances: [")
        .ok_or("invalid owner state framing")?;
    let next = sequence
        .parse::<u64>()
        .map_err(|e| e.to_string())?
        .checked_add(1)
        .ok_or("owner ID exhausted")?;
    if (!old.is_empty()
        && (!old.starts_with("EffectState { id: InstanceId(") || !old.ends_with(" }")))
        || old.contains("target: Player")
        || old.contains("taunt-hit-penalty")
    {
        return Err("unexpected old actor/taunt state in the unchanged169 chronology".into());
    }
    if !matches!(recipient, "Player" | "Enemy") {
        return Err("invalid recipient".into());
    }
    let new = format!(
        "EffectState {{ id: InstanceId({next}), effect: EffectId(\"taunt-hit-penalty\"), source: Player, target: {recipient}, remaining: Actions(1), application_order: {next}, renewed_at: {next} }}"
    );
    Ok((
        format!(
            "EffectCheckpoint {{ sequence: {next}, instances: [{old}{}{new}] }}",
            if old.is_empty() { "" } else { ", " }
        ),
        next,
    ))
}
fn validate_first(before: &Value, after: &Value) -> Result<(&'static str, u64), String> {
    let (a, b) = (combat(before)?, combat(after)?);
    let (from, to) = (motion(before)?, motion(after)?);
    let recipient = if a.next_roll < 11 { "Enemy" } else { "Player" };
    let (owner, id) = expected_owner(&a.owner_checkpoint, recipient)?;
    let aw = a.rng_word_pos.parse::<u128>().map_err(|e| e.to_string())?;
    let bw = b.rng_word_pos.parse::<u128>().map_err(|e| e.to_string())?;
    if a.turn != PLAYER_TURN
        || a.presentation_busy
        || b.turn != ENEMY_TURN
        || !b.presentation_busy
        || a.next_roll >= 100
        || b.next_roll >= 100
        || bw <= aw
        || b.owner_checkpoint != owner
        || from != to
        || ![
            from.player_x,
            from.player_staged_x,
            from.enemy_x,
            from.enemy_staged_x,
        ]
        .into_iter()
        .all(f32::is_finite)
        || (from.player_x - from.player_staged_x).abs() > 0.02
        || (from.enemy_x - from.enemy_staged_x).abs() > 0.02
        || from.enemy_staged_x - from.player_staged_x < 140.
        || before["settings"]["reduced_motion"] != true
        || after["settings"] != before["settings"]
    {
        return Err(format!(
            "invalid FIRST accepted taunt owner/recipient/RNG progress/turn/held presentation/no-displacement: {a:?}/{b:?}/{from:?}/{to:?}"
        ));
    }
    Ok((recipient, id))
}
fn validate_first_observation(
    before: &Value,
    first: &Value,
) -> Result<(&'static str, u64), String> {
    let (recipient, id) = validate_first(before, first)?;
    // Never wait past an already-present bad FIRST summary. Absence/layout
    // readiness is distinct from invalid semantic/font/opacity facts.
    summary_state(first, recipient, id)?;
    Ok((recipient, id))
}
fn validate_present_summary(after: &Value, recipient: &str, id: u64) -> Result<(), String> {
    let effects = &after["palette"]["effects"];
    let texts = effects["texts"]
        .as_array()
        .ok_or("missing actual effect Text facts")?;
    for text in texts {
        let taunt = text["instance"] == id
            || text["text"]
                .as_str()
                .is_some_and(|s| s.starts_with("Batjocorit"));
        if taunt {
            if text["instance"] != id || text["side"] != recipient {
                return Err("FIRST present taunt text has wrong recipient or instance".into());
            }
            let expected = match text["kind"].as_str() {
                Some("shape") => "-",
                Some("label-duration") => "Batjocorit · 1 acțiune",
                _ => return Err("wrong present taunt text role".into()),
            };
            if text["text"] != expected {
                return Err("FIRST present taunt text has wrong duration/negative shape".into());
            }
            // Same actual-text readability floor/full-opacity contract as162,
            // for BOTH roles. Bad/missing facts are fatal, never readiness lag.
            if !text["font_px"]
                .as_f64()
                .is_some_and(|font| font.is_finite() && font >= 13.0)
                || !text["alpha"]
                    .as_f64()
                    .is_some_and(|alpha| alpha.is_finite() && alpha >= 0.99)
            {
                return Err("FIRST present taunt label/shape has unreadable font or invisible/missing alpha".into());
            }
        }
    }
    let rows = effects["rows"]
        .as_array()
        .ok_or("missing actual effect row facts")?;
    if rows.iter().any(|row| {
        row["instance"] == id && (row["side"] != recipient || row["action_like"] != false)
    }) {
        return Err("FIRST present taunt row has wrong recipient or action semantics".into());
    }
    Ok(())
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SummaryState {
    Absent,
    PendingLayout,
    Ready,
}
fn summary_state(after: &Value, recipient: &str, id: u64) -> Result<SummaryState, String> {
    // Err is PRESENT-INVALID, and must propagate on FIRST and every later
    // observation. Only absence/correct-but-unlaid-out UI may use the old bound.
    validate_present_summary(after, recipient, id)?;
    let effects = &after["palette"]["effects"];
    let present = effects["texts"].as_array().unwrap().iter().any(|text| {
        text["instance"] == id
            || text["text"]
                .as_str()
                .is_some_and(|text| text.starts_with("Batjocorit"))
    }) || effects["rows"]
        .as_array()
        .unwrap()
        .iter()
        .any(|row| row["instance"] == id);
    if !present {
        return Ok(SummaryState::Absent);
    }
    if summary_ready(after, recipient, id).is_ok() {
        Ok(SummaryState::Ready)
    } else {
        Ok(SummaryState::PendingLayout)
    }
}
fn summary_ready(after: &Value, recipient: &str, id: u64) -> Result<(), String> {
    validate_present_summary(after, recipient, id)?;
    let effects = &after["palette"]["effects"];
    let texts = effects["texts"]
        .as_array()
        .ok_or("missing actual effect Text facts")?;
    let rows = effects["rows"]
        .as_array()
        .ok_or("missing actual effect row facts")?;
    let mut labels = 0;
    let mut shapes = 0;
    for text in texts {
        if text["text"] == "Batjocorit · 1 acțiune" {
            labels += 1;
            if text["kind"] != "label-duration"
                || text["side"] != recipient
                || text["instance"] != id
                || text["fully_visible"] != true
                || !text["glyph_count"].as_u64().is_some_and(|n| n > 0)
                || !text["alpha"].as_f64().is_some_and(|a| a > 0.95)
            {
                return Err(
                    "taunt label is wrong-side/instance, clipped, missing glyphs or invisible"
                        .into(),
                );
            }
        }
        if text["instance"] == id && text["kind"] == "shape" {
            shapes += 1;
            if text["text"] != "-"
                || text["side"] != recipient
                || text["fully_visible"] != true
                || !text["glyph_count"].as_u64().is_some_and(|n| n > 0)
            {
                return Err(
                    "canonical negative minus fallback is missing/clipped/wrong-side".into(),
                );
            }
        }
    }
    if labels != 1
        || shapes != 1
        || effects["strip_ready"] != true
        || !rows.iter().any(|row| {
            row["instance"] == id
                && row["side"] == recipient
                && row["fully_visible"] == true
                && row["action_like"] == false
        })
    {
        return Err(
            "canonical visible Batjocorit1 summary/negative shape/read-only row not ready".into(),
        );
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
    let saved = save_chronology(dir, &chronology); // unconditional, including preparation/schema failures
    match (result, saved) {
        (Err(a), Err(b)) => Err(format!("{a}; chronology flush also failed: {b}")),
        (Err(a), _) => Err(a),
        (Ok(()), saved) => saved,
    }
}
fn exercise_phone(
    checkpoint: &Checkpoint,
    viewport: &ViewportSpec,
    dir: &std::path::Path,
    chronology: &mut Vec<Value>,
) -> Result<(), String> {
    let initial = observe(checkpoint)?;
    record_initial(&initial, chronology)?;
    send_command(checkpoint, json!({"cmd":"setTimePaused","paused":false}))?;
    let started = Instant::now();
    let mut completed = None;
    for frame in 0..420 {
        if started.elapsed() > Duration::from_secs(20) {
            break;
        }
        checkpoint.wait_for_frame()?;
        let current = observe(checkpoint)?;
        chronology.push(
            json!({"phase":"release-real-pending169-reply","frame":frame,"observation":current}),
        );
        let state = combat(&current)?;
        if state.turn == PLAYER_TURN && !state.presentation_busy {
            completed = Some(current);
            break;
        }
    }
    let completed=completed.ok_or("pending ordinary169 enemy reply did not finish at live quiescent Player; do not change seed/clock/policy")?;
    chronology.push(json!({"phase":"ordinary-enemy-reply-completed","observation":completed}));
    send_command(checkpoint, json!({"cmd":"setTimePaused","paused":true}))?;
    settle(checkpoint)?;
    let stable = observe(checkpoint)?;
    focus(checkpoint, "special", true)?;
    chronology
        .push(json!({"phase":"real-keyboard-Special-focused","observation":observe(checkpoint)?}));
    checkpoint.press_key("Enter")?;
    wait_for_open_category(checkpoint, "special")?;
    focus(checkpoint, "batjocura", false)?;
    let before = observe(checkpoint)?;
    chronology.push(json!({"phase":"real-taunt-before","observation":before}));
    same_duel(&stable, &before)?;
    validate_ready(&before)?;
    let png = checkpoint.screenshot_png(viewport.width, viewport.height)?;
    artifacts::write_artifact(dir, "taunt-before.png", png).map_err(|e| e.to_string())?;
    same_duel(&before, &observe(checkpoint)?)?;
    checkpoint.press_key("Enter")?;
    let mut first = None;
    for frame in 0..FOCUS_SETTLE_MAX_FRAMES {
        checkpoint.wait_for_frame()?;
        let current = observe(checkpoint)?;
        chronology.push(
            json!({"phase":"taunt-observed-after-enter","frame":frame,"observation":current}),
        );
        if combat(&current)?.presentation_busy {
            first = Some(current);
            break;
        }
    }
    let first = first.ok_or("taunt never reached its first accepted held presentation")?;
    let (recipient, id) = validate_first_observation(&before, &first)?; // validate FIRST, never search for a later good core endpoint
    chronology.push(
        json!({"phase":"FIRST-accepted-taunt-core","recipient":recipient,"observation":first}),
    );
    // UI consumer/layout may lag the combat emission by a frame. Core state
    // must remain byte-identical to FIRST throughout, not merely look right later.
    let mut visible = if summary_state(&first, recipient, id)? == SummaryState::Ready {
        Some(first.clone())
    } else {
        None
    };
    for frame in 0..FOCUS_SETTLE_MAX_FRAMES {
        if visible.is_some() {
            break;
        }
        checkpoint.wait_for_frame()?;
        let current = observe(checkpoint)?;
        chronology.push(
            json!({"phase":"summary-layout-after-FIRST","frame":frame,"observation":current}),
        );
        same_duel(&first, &current)?;
        validate_first(&before, &current)?;
        // Retry only glyph/layout readiness, never wrong first-present
        // semantics/recipient/duration/role. Those fail immediately.
        if summary_state(&current, recipient, id)? == SummaryState::Ready {
            visible = Some(current);
            break;
        }
    }
    let visible = visible.ok_or(
        "canonical Batjocorit1 summary never became fully visible for FIRST accepted recipient",
    )?;
    for frame in 1..=8 {
        checkpoint.wait_for_frame()?;
        let held = observe(checkpoint)?;
        chronology.push(json!({"phase":"held-taunt-no-extra-sample-or-enemy-reply","frame":frame,"observation":held}));
        same_duel(&first, &held)?;
        validate_first(&before, &held)?;
        summary_ready(&held, recipient, id)?;
    }
    let png = checkpoint.screenshot_png(viewport.width, viewport.height)?;
    artifacts::write_artifact(dir, "taunt-after.png", png).map_err(|e| e.to_string())?;
    let after = observe(checkpoint)?;
    chronology.push(json!({"phase":"post-capture","observation":after}));
    same_duel(&first, &after)?;
    summary_ready(&after, recipient, id)?;
    artifacts::write_artifact(dir,"taunt-facts.json",serde_json::to_vec_pretty(&json!({"before":before,"FIRST":first,"visible":visible,"after":after,"recipient":recipient,"chronology":chronology})).map_err(|e|e.to_string())?).map_err(|e|e.to_string())?;
    artifacts::write_artifact(dir,"taunt-notes.log","Original normal→130→162→169 strict FIRST; LAST real pending enemy reply, real keyboard Special + Batjocură at unchanged seed20/Voinicul c2/chance11/cost5. Either sampled outcome accepted, canonical owner and actual visible Batjocorit1 negative/read-only summary checked for correct recipient; exact FIRST core endpoint frozen across layout/8heldframes/captures. Existing RNG facts prove progress then no extra held draws, NOT a promised raw-word delta. Existing actual/staged motion proves no displacement. Native separately proves exact pools/expiry/one probability sample with cloned stream/full plugins after normal intro. PNGs require parent raster inspection; no baselines accepted, no normal tween/clock repair/pool telemetry claim, no reset/new bridge/harness/workflow.\n").map_err(|e|e.to_string())?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn initial() -> Value {
        json!({"palette":{"effects":{"owner_checkpoint":"EffectCheckpoint { sequence: 5, instances: [] }","rng_word_pos":"12","next_roll":72,"turn":"CombatTurn { side: Enemy, over: false }","presentation_busy":true}},"settings":{"reduced_motion":true},"motion":{"player_x":-30.,"player_staged_x":-30.,"enemy_x":220.,"enemy_staged_x":220.}})
    }
    fn pair(success: bool) -> (Value, Value) {
        let mut a = initial();
        a["palette"]["effects"]["turn"] = json!("CombatTurn { side: Player, over: false }");
        a["palette"]["effects"]["presentation_busy"] = json!(false);
        a["palette"]["effects"]["next_roll"] = json!(if success { 3 } else { 72 });
        let mut b = a.clone();
        let recipient = if success { "Enemy" } else { "Player" };
        b["palette"]["effects"]["turn"] = json!("CombatTurn { side: Enemy, over: false }");
        b["palette"]["effects"]["presentation_busy"] = json!(true);
        b["palette"]["effects"]["rng_word_pos"] = json!("13");
        b["palette"]["effects"]["next_roll"] = json!(42);
        // Literal producer-derived EffectState Debug spelling, independent of builder.
        b["palette"]["effects"]["owner_checkpoint"] = json!(format!(
            "EffectCheckpoint {{ sequence: 6, instances: [EffectState {{ id: InstanceId(6), effect: EffectId(\"taunt-hit-penalty\"), source: Player, target: {recipient}, remaining: Actions(1), application_order: 6, renewed_at: 6 }}] }}"
        ));
        (a, b)
    }
    #[test]
    fn taunt_stays_last_after_original_baseline_and_all_three_prior_proofs() {
        let source = include_str!("../fight_palette_accessible.rs");
        let operations = [
            "baseline::handle(",
            "strikes::exercise(",
            "effects::exercise(",
            "shove::exercise(",
            "taunt::exercise(",
        ];
        let positions: Vec<_> = operations
            .into_iter()
            .map(|operation| {
                assert_eq!(
                    source.matches(operation).count(),
                    1,
                    "must neither replace nor duplicate {operation}"
                );
                source.find(operation).unwrap()
            })
            .collect();
        assert!(positions.windows(2).all(|pair| pair[0] < pair[1]));
        assert!(source.contains("const FIGHT_PALETTE_SEED: u64 = 20;"));
        assert!(source.contains("const FIGHT_PALETTE_PRESET: &str = \"Voinicul\";"));
    }
    #[test]
    fn taunt_initial_retains_raw_before_actual_turn_wire_and_settings_gate() {
        let good = initial();
        assert!(record_initial(&good, &mut Vec::new()).is_ok());
        for wire in [
            "Enemy",
            "Player",
            "CombatTurn { side: Enemy, over: true }",
            "CombatTurn { side: Player, over: false }",
            "CombatTurn{ side: Enemy, over: false }",
        ] {
            let mut bad = good.clone();
            bad["palette"]["effects"]["turn"] = json!(wire);
            let mut chronology = Vec::new();
            assert!(record_initial(&bad, &mut chronology).is_err());
            assert_eq!(chronology[0]["observation"], bad);
        }
        let raw = json!({"opaque":42});
        let mut chronology = Vec::new();
        assert!(record_initial(&raw, &mut chronology).is_err());
        assert_eq!(chronology[0]["observation"], raw);
    }
    #[test]
    fn taunt_core_both_outcomes_use_actual_wire_owner_recipient_and_no_displacement() {
        for success in [false, true] {
            let (a, b) = pair(success);
            assert_eq!(
                validate_first(&a, &b).unwrap(),
                (if success { "Enemy" } else { "Player" }, 6)
            );
            for pointer in [
                "/motion/player_x",
                "/motion/player_staged_x",
                "/motion/enemy_x",
                "/motion/enemy_staged_x",
            ] {
                let mut bad = b.clone();
                *bad.pointer_mut(pointer).unwrap() = json!(999.);
                assert!(validate_first(&a, &bad).is_err());
            }
            for replacement in ["taunt-hit-penalty2", "guard"] {
                let mut bad = b.clone();
                bad["palette"]["effects"]["owner_checkpoint"] = json!(
                    bad["palette"]["effects"]["owner_checkpoint"]
                        .as_str()
                        .unwrap()
                        .replace("taunt-hit-penalty", replacement)
                );
                assert!(validate_first(&a, &bad).is_err());
            }
            for wire in [
                "Enemy",
                "CombatTurn { side: Enemy, over: true }",
                "CombatTurn { side: Player, over: false }",
            ] {
                let mut bad = b.clone();
                bad["palette"]["effects"]["turn"] = json!(wire);
                assert!(validate_first(&a, &bad).is_err());
            }
            let mut bad = b.clone();
            bad["palette"]["effects"]["rng_word_pos"] =
                a["palette"]["effects"]["rng_word_pos"].clone();
            assert!(validate_first(&a, &bad).is_err());
            let mut bad = b.clone();
            bad["palette"]["effects"]["presentation_busy"] = json!(false);
            assert!(validate_first(&a, &bad).is_err());
        }
    }
    #[test]
    fn taunt_summary_requires_correct_recipient_negative_shape_real_glyph_visibility_and_read_only_row()
     {
        for success in [false, true] {
            let (_, mut good) = pair(success);
            let side = if success { "Enemy" } else { "Player" };
            good["palette"]["effects"]["texts"] = json!([
                {"instance":6,"side":side,"kind":"label-duration","text":"Batjocorit · 1 acțiune","fully_visible":true,"glyph_count":21,"alpha":1.,"font_px":14.},
                {"instance":6,"side":side,"kind":"shape","text":"-","fully_visible":true,"glyph_count":1,"alpha":1.,"font_px":14.}
            ]);
            good["palette"]["effects"]["rows"] =
                json!([{"instance":6,"side":side,"fully_visible":true,"action_like":false}]);
            good["palette"]["effects"]["strip_ready"] = json!(true);
            assert!(summary_ready(&good, side, 6).is_ok());
            for (pointer, value) in [
                (
                    "/palette/effects/texts/0/side",
                    json!(if success { "Player" } else { "Enemy" }),
                ),
                ("/palette/effects/texts/0/instance", json!(7)),
                (
                    "/palette/effects/texts/0/text",
                    json!("Batjocorit · 2 acțiuni"),
                ),
                ("/palette/effects/texts/1/text", json!("+")),
                ("/palette/effects/texts/0/fully_visible", json!(false)),
                ("/palette/effects/texts/0/glyph_count", json!(0)),
                ("/palette/effects/rows/0/action_like", json!(true)),
            ] {
                let mut bad = good.clone();
                *bad.pointer_mut(pointer).unwrap() = value;
                assert!(summary_ready(&bad, side, 6).is_err(), "accepted {pointer}");
                if !pointer.ends_with("fully_visible") && !pointer.ends_with("glyph_count") {
                    assert!(
                        validate_present_summary(&bad, side, 6).is_err(),
                        "must reject FIRST wrong semantics, not seek a later good frame"
                    );
                }
            }
            let mut not_yet = good;
            not_yet["palette"]["effects"]["texts"] = json!([]);
            not_yet["palette"]["effects"]["rows"] = json!([]);
            assert!(validate_present_summary(&not_yet, side, 6).is_ok());
            assert!(summary_ready(&not_yet, side, 6).is_err());
        }
    }
    fn summary_pair(success: bool) -> (Value, Value) {
        let (before, mut after) = pair(success);
        let side = if success { "Enemy" } else { "Player" };
        let rect = json!({"x":16.,"y":650.,"width":180.,"height":20.});
        after["palette"]["effects"]["texts"] = json!([
            {"instance":6,"side":side,"kind":"label-duration","text":"Batjocorit · 1 acțiune","font_px":14.,"glyph_count":19,"alpha":1.,"fully_visible":true,"rect":rect},
            {"instance":6,"side":side,"kind":"shape","text":"-","font_px":14.,"glyph_count":1,"alpha":1.,"fully_visible":true,"rect":rect}
        ]);
        after["palette"]["effects"]["rows"] = json!([{"instance":6,"side":side,"fully_visible":true,"action_like":false,"rect":rect}]);
        after["palette"]["effects"]["strip_ready"] = json!(true);
        (before, after)
    }
    #[test]
    fn taunt_wrong_first_then_correct_later_must_fail_before_readiness_retry() {
        for success in [false, true] {
            let (before, good) = summary_pair(success);
            for (pointer, value) in [
                (
                    "/palette/effects/texts/0/side",
                    json!(if success { "Player" } else { "Enemy" }),
                ),
                ("/palette/effects/texts/0/instance", json!(7)),
                (
                    "/palette/effects/texts/0/text",
                    json!("Batjocorit · 2 acțiuni"),
                ),
                ("/palette/effects/texts/1/text", json!("+")),
                ("/palette/effects/rows/0/action_like", json!(true)),
            ] {
                let mut first = good.clone();
                *first.pointer_mut(pointer).unwrap() = value;
                assert!(
                    validate_first(&before, &first).is_ok(),
                    "core alone cannot detect this summary defect"
                );
                let result = validate_first_observation(&before, &first)
                    .and_then(|(side, id)| summary_ready(&good, side, id));
                assert!(
                    result.is_err(),
                    "wrong FIRST {pointer} must not disappear behind later correct UI"
                );
            }
        }
    }
    #[test]
    fn taunt_present_font_or_alpha_bad_facts_are_fatal_not_layout_pending() {
        for success in [false, true] {
            let (before, good) = summary_pair(success);
            let side = if success { "Enemy" } else { "Player" };
            assert!(summary_ready(&good, side, 6).is_ok());
            for role in 0..2 {
                for (field, value) in [
                    ("font_px", json!(12.99)),
                    ("font_px", Value::Null),
                    ("font_px", json!("NaN")),
                    ("alpha", json!(0.)),
                    ("alpha", json!(0.98)),
                    ("alpha", Value::Null),
                    ("alpha", json!("Infinity")),
                ] {
                    let mut bad = good.clone();
                    bad["palette"]["effects"]["texts"][role][field] = value;
                    assert!(
                        validate_present_summary(&bad, side, 6).is_err(),
                        "present {role}/{field} must be fatal"
                    );
                    assert!(validate_first_observation(&before, &bad).is_err());
                }
                for field in ["font_px", "alpha"] {
                    let mut bad = good.clone();
                    bad["palette"]["effects"]["texts"][role]
                        .as_object_mut()
                        .unwrap()
                        .remove(field);
                    assert!(
                        validate_present_summary(&bad, side, 6).is_err(),
                        "missing {role}/{field} cannot be retried"
                    );
                }
            }
        }
        assert!(
            serde_json::Number::from_f64(f64::NAN).is_none(),
            "JSON has no numeric NaN; nonfinite producer values become null and must fail above"
        );
    }
    #[test]
    fn taunt_first_and_intermediate_observations_distinguish_absence_layout_and_invalid() {
        for success in [false, true] {
            let (before, good) = summary_pair(success);
            let side = if success { "Enemy" } else { "Player" };
            let mut absent = good.clone();
            absent["palette"]["effects"]["texts"] = json!([]);
            absent["palette"]["effects"]["rows"] = json!([]);
            absent["palette"]["effects"]["strip_ready"] = json!(false);
            assert!(validate_first_observation(&before, &absent).is_ok());
            assert_eq!(
                summary_state(&absent, side, 6).unwrap(),
                SummaryState::Absent
            );
            same_duel(&absent, &good).unwrap();
            assert_eq!(
                summary_state(&good, side, 6).unwrap(),
                SummaryState::Ready,
                "missing FIRST then actual ready UI may complete within existing bound"
            );
            let mut pending = good.clone();
            pending["palette"]["effects"]["texts"][0]["glyph_count"] = json!(0);
            pending["palette"]["effects"]["texts"][0]["fully_visible"] = json!(false);
            assert_eq!(
                summary_state(&pending, side, 6).unwrap(),
                SummaryState::PendingLayout
            );
            assert!(
                summary_ready(&pending, side, 6).is_err(),
                "held snapshots must be fully ready, not restart grace"
            );
            assert!(
                !(0..FOCUS_SETTLE_MAX_FRAMES)
                    .any(|_| summary_state(&absent, side, 6).unwrap() == SummaryState::Ready),
                "absence is not success at the existing bounded deadline"
            );
            for (index, field, value) in [
                (0, "text", json!("Batjocorit · 2 acțiuni")),
                (1, "text", json!("+")),
                (1, "alpha", json!(0.)),
                (0, "font_px", json!(12.)),
            ] {
                let mut wrong = good.clone();
                wrong["palette"]["effects"]["texts"][index][field] = value;
                same_duel(&good, &wrong).unwrap();
                assert!(
                    summary_state(&wrong, side, 6).is_err(),
                    "bad intermediate pending observation must fail immediately"
                );
                let held_result =
                    summary_ready(&wrong, side, 6).and_then(|()| summary_ready(&good, side, 6));
                assert!(
                    held_result.is_err(),
                    "bad intermediate held frame cannot be healed by later valid UI"
                );
            }
            let mut floor = good.clone();
            for text in floor["palette"]["effects"]["texts"].as_array_mut().unwrap() {
                text["font_px"] = json!(13.);
                text["alpha"] = json!(0.99);
            }
            assert_eq!(
                summary_state(&floor, side, 6).unwrap(),
                SummaryState::Ready,
                "same162 finite13px/fullopacity threshold, both roles"
            );
        }
        let source = include_str!("taunt.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap();
        let tail = source.split("let first = first.ok_or").nth(1).unwrap();
        assert!(
            tail.find("validate_first_observation(").unwrap()
                < tail.find("checkpoint.wait_for_frame()?").unwrap(),
            "actual continuation must check FIRST before any further observed frame"
        );
    }
    fn ready_fixture(reason: &str) -> Value {
        let (mut good, _) = pair(false);
        let rect = |x, y, width, height| json!({"x":x,"y":y,"width":width,"height":height});
        good["palette"]["button_count"] = json!(1);
        good["palette"]["focus"] = json!({"focused_id":"batjocura","focused_is_category":false,"focused_is_disabled":false,"focus_marker_visible":true,"focused_reason_text":reason});
        good["palette"]["phone"] = json!({"visible_category_count":5,"open_category":"special","open_action_ids":["batjocura"],"fits_in_window":true,"min_target_size":56.,"overlaps_status_panels":false,"overlaps_fighter_region":false,"overlaps_log_panel":false,"targets":[rect(16.,708.,358.,56.),rect(16.,772.,65.2,56.),rect(89.2,772.,65.2,56.),rect(162.4,772.,65.2,56.),rect(235.6,772.,65.2,56.),rect(308.8,772.,65.2,56.)]});
        good["palette"]["effects"]["layout"] =
            json!({"window":rect(0.,0.,390.,844.),"palette":rect(16.,708.,358.,120.)});
        good
    }
    #[test]
    fn taunt_fixture_matches_actual_voinicul_source_not_wrong_c3_plan() {
        let source = include_str!("../../../../src/creation/draft.rs");
        let attrs = source
            .split_once("Self::Voinicul => Attributes {")
            .unwrap()
            .1
            .split_once("},")
            .unwrap()
            .0;
        let charisma: u32 = attrs
            .lines()
            .find_map(|line| line.trim().strip_prefix("carisma:"))
            .unwrap()
            .trim()
            .trim_end_matches(',')
            .parse()
            .unwrap();
        assert_eq!(
            charisma, 2,
            "unchanged authoritative Voinicul preset, not a copied mock"
        );
        let reason = format!("{}% · -5 stamina", (5 + 3 * charisma).min(60));
        assert_eq!(reason, "11% · -5 stamina");
        assert!(
            validate_ready(&ready_fixture(&reason)).is_ok(),
            "actual source c2 / original CI PNG 11% must be accepted, not pre-edit c3/14 assumption"
        );
    }
    #[test]
    fn taunt_zero_based_real_bridge_samples_10_success_11_backfire() {
        assert!(
            include_str!("../../../../src/review/effects.rs")
                .contains("next_roll: rng.0.clone().random_range(0..100u32)")
        );
        for (roll, success) in [(0, true), (10, true), (11, false), (13, false), (99, false)] {
            let (mut before, after) = pair(success);
            before["palette"]["effects"]["next_roll"] = json!(roll);
            assert!(
                validate_first(&before, &after).is_ok(),
                "real zero-based bridge sample {roll} must use chance11 without a one-based conversion"
            );
        }
    }
    #[test]
    fn taunt_ready_keeps_five_categories_all_six_targets_cost_chance_and_geometry_strict() {
        let good = ready_fixture("11% · -5 stamina");
        assert!(validate_ready(&good).is_ok());
        for (pointer, value) in [
            ("/palette/phone/visible_category_count", json!(4)),
            ("/palette/button_count", json!(0)),
            (
                "/palette/focus/focused_reason_text",
                json!("11% · -7 stamina"),
            ),
            (
                "/palette/focus/focused_reason_text",
                json!("8% · -5 stamina"),
            ),
            (
                "/palette/focus/focused_reason_text",
                json!("14% · -5 stamina"),
            ),
            ("/palette/phone/targets/5/width", json!(43.)),
            ("/palette/phone/targets/5/x", json!(999.)),
            ("/palette/phone/targets/5/x", json!(16.)),
            ("/palette/phone/overlaps_log_panel", json!(true)),
        ] {
            let mut bad = good.clone();
            *bad.pointer_mut(pointer).unwrap() = value;
            assert!(validate_ready(&bad).is_err(), "accepted {pointer}");
        }
    }
    #[test]
    fn taunt_raw_preparation_failure_flushes_real_temp_file() {
        let dir = std::env::temp_dir().join(format!("rff-taunt-raw-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let raw = json!({"palette":{"effects":{"turn":"Enemy","opaque":"retain"}}});
        let mut chronology = Vec::new();
        assert!(record_initial(&raw, &mut chronology).is_err());
        save_chronology(&dir, &chronology).unwrap();
        let saved: Value =
            serde_json::from_slice(&std::fs::read(dir.join("taunt-chronology.json")).unwrap())
                .unwrap();
        assert_eq!(saved.as_array().unwrap().len(), 1);
        assert_eq!(saved[0]["observation"], raw);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn taunt_owner_append_preserves_unrelated_enemy_guard_and_rejects_old_actor_state() {
        let before = "EffectCheckpoint { sequence: 8, instances: [EffectState { id: InstanceId(8), effect: EffectId(\"guard\"), source: Enemy, target: Enemy, remaining: Actions(1), application_order: 8, renewed_at: 8 }] }";
        let (after, id) = expected_owner(before, "Player").unwrap();
        assert_eq!(id, 9);
        assert!(after.contains("effect: EffectId(\"guard\"), source: Enemy, target: Enemy, remaining: Actions(1), application_order: 8, renewed_at: 8"));
        assert!(
            expected_owner(&before.replace("target: Enemy", "target: Player"), "Player").is_err()
        );
        assert!(expected_owner("owner", "Player").is_err());
        assert!(
            expected_owner(
                "EffectCheckpoint { sequence: 18446744073709551615, instances: [] }",
                "Enemy"
            )
            .is_err()
        );
    }
}
