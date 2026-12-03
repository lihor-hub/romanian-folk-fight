//! #130: additive real strike-text/phone evidence after original baselines.
//! Reads only existing review facts; never resolves a gameplay action.
use super::*;

const EXPECTED: [(&str, i32, i32); 3] = [
    ("quick-strike", 89, 7),
    ("normal-strike", 79, 9),
    ("heavy-strike", 69, 11),
];

#[derive(serde::Deserialize, Debug, Clone)]
struct Rect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}
impl Rect {
    fn positive(&self) -> bool {
        [self.x, self.y, self.width, self.height]
            .into_iter()
            .all(f32::is_finite)
            && self.width > 0.0
            && self.height > 0.0
    }
    fn contains(&self, other: &Self) -> bool {
        self.positive()
            && other.positive()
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
#[derive(serde::Deserialize)]
struct Panel {
    rect: Rect,
}
#[derive(serde::Deserialize)]
struct Layout {
    mobile: bool,
    stage: Rect,
    window: Rect,
    palette: Rect,
    panels: Vec<Panel>,
    logs: Vec<Rect>,
    fighters: [Rect; 2],
}
#[derive(serde::Deserialize, PartialEq, Debug)]
struct CombatState {
    owner_checkpoint: String,
    rng_word_pos: String,
    next_roll: u32,
    turn: String,
    presentation_busy: bool,
}
#[derive(serde::Deserialize)]
struct State {
    #[serde(flatten)]
    combat: CombatState,
    layout: Layout,
}
#[derive(serde::Deserialize)]
struct Phone {
    visible_category_count: usize,
    open_category: Option<String>,
    open_action_ids: Vec<String>,
    targets: Vec<Rect>,
    fits_in_window: bool,
    min_target_size: f32,
    overlaps_status_panels: bool,
    overlaps_fighter_region: bool,
    overlaps_log_panel: bool,
}
#[derive(serde::Deserialize)]
struct Facts {
    button_count: usize,
    fits: bool,
    phone: Option<Phone>,
    focus: Option<FocusSnapshot>,
    effects: State,
}
// Local observations only; no new producer/query fields or command API.
const STRIKE_OBSERVATION: &str = "JSON.stringify({palette:localStorage.getItem('rff_review_palette_v1'),a11y:localStorage.getItem('rff_review_a11y_v1')})";
struct Observed {
    raw: String,
    palette: serde_json::Value,
    a11y: serde_json::Value,
    facts: Facts,
    snapshot: PaletteSnapshot,
    entity: String,
}
fn decode_payload(raw: &str) -> Result<(serde_json::Value, serde_json::Value), String> {
    let pair: serde_json::Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    let palette = serde_json::from_str(pair["palette"].as_str().ok_or("missing raw palette")?)
        .map_err(|e| e.to_string())?;
    let a11y = serde_json::from_str(pair["a11y"].as_str().ok_or("missing raw a11y")?)
        .map_err(|e| e.to_string())?;
    Ok((palette, a11y))
}
fn decode_observed(raw: &str) -> Result<Observed, String> {
    let (palette, a11y) = decode_payload(raw)?;
    let entity = a11y["focused_entity"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or("missing/invalid real focused entity")?
        .to_owned();
    let snapshot: PaletteSnapshot =
        serde_json::from_value(palette.clone()).map_err(|e| e.to_string())?;
    let facts: Facts = serde_json::from_value(palette.clone()).map_err(|e| e.to_string())?;
    if !palette
        .get("focus")
        .is_some_and(|v| v.is_null() || v.is_object())
        || snapshot.focus.as_ref().is_some_and(|f| {
            f.focused_id.is_empty()
                || !palette["focus"]
                    .get("focused_reason_text")
                    .is_some_and(|v| v.is_null() || v.is_string())
        })
    {
        return Err("invalid local focused identity schema".into());
    }
    Ok(Observed {
        raw: raw.into(),
        palette,
        a11y,
        facts,
        snapshot,
        entity,
    })
}
fn wait_arrow(
    before: &Observed,
    press: impl FnOnce() -> Result<(), String>,
    mut poll: impl FnMut(usize) -> Result<Observed, String>,
) -> Result<Observed, String> {
    press()?;
    for frame in 0..FOCUS_SETTLE_MAX_FRAMES {
        let sample = poll(frame)?;
        let moved = match (&before.snapshot.focus, &sample.snapshot.focus) {
            (Some(a), Some(b)) => {
                (a.focused_id.as_str(), a.focused_is_category)
                    != (b.focused_id.as_str(), b.focused_is_category)
            }
            // Pause is legitimately absent from palette.focus. None ALONE is
            // never movement: require changed, validated REAL entity identity.
            _ => before.entity != sample.entity,
        };
        if moved {
            return Ok(sample);
        }
    }
    Err("strike Arrow never moved actual focus within existing120-frame bound".into())
}
struct StrikeTrace<'a> {
    dir: &'a std::path::Path,
    baseline_raw: Option<String>,
    last_raw: Option<String>,
    last_phase: String,
}
impl<'a> StrikeTrace<'a> {
    fn new(dir: &'a std::path::Path) -> Result<Self, String> {
        artifacts::write_artifact(dir, "strike-costs-chronology.jsonl", "")
            .map_err(|e| e.to_string())?;
        Ok(Self {
            dir,
            baseline_raw: None,
            last_raw: None,
            last_phase: String::new(),
        })
    }
    fn event(&self, value: serde_json::Value) -> Result<(), String> {
        use std::io::Write;
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(self.dir.join("strike-costs-chronology.jsonl"))
            .map_err(|e| e.to_string())?;
        writeln!(file, "{value}")
            .and_then(|()| file.flush())
            .map_err(|e| e.to_string())
    }
    fn acquire(&mut self, phase: &str, raw: String) -> Result<Observed, String> {
        // Flush literal pair strings BEFORE JSON/schema/identity validation.
        if phase == "baseline-AS-ORIGINALLY-SAMPLED" {
            self.baseline_raw = Some(raw.clone());
        }
        self.last_raw = Some(raw.clone());
        self.last_phase = phase.into();
        self.event(serde_json::json!({"phase":phase,"raw_before_decode":raw}))?;
        let (palette, a11y) = decode_payload(&raw)?;
        self.event(serde_json::json!({"phase":phase,"decoded_palette_before_validation":palette,"decoded_a11y_before_validation":a11y}))?;
        decode_observed(&raw)
    }
    fn pair(&self, before: &Observed, after: &Observed) -> Result<(), String> {
        let mut differences = Vec::new();
        for path in [
            "/effects/owner_checkpoint",
            "/effects/rng_word_pos",
            "/effects/next_roll",
            "/effects/turn",
            "/effects/presentation_busy",
            "/focus/focused_id",
            "/focus/focused_is_category",
            "/focus/focused_is_disabled",
            "/focus/focused_reason_text",
            "/focus/focus_marker_visible",
        ] {
            if before.palette.pointer(path) != after.palette.pointer(path) {
                differences.push(serde_json::json!({"field":path,"before":before.palette.pointer(path),"after":after.palette.pointer(path)}));
            }
        }
        let before_category = before
            .facts
            .phone
            .as_ref()
            .and_then(|p| p.open_category.as_ref());
        let after_category = after
            .facts
            .phone
            .as_ref()
            .and_then(|p| p.open_category.as_ref());
        if before_category != after_category {
            differences.push(serde_json::json!({"field":"/phone/open_category","before":before_category,"after":after_category}));
        }
        artifacts::write_artifact(self.dir,"strike-costs-restore-pair.json",serde_json::to_vec_pretty(&serde_json::json!({
            "before_raw":before.raw,"after_raw":after.raw,
            "before_palette":before.palette,"after_palette":after.palette,
            "before_a11y":before.a11y,"after_a11y":after.a11y,
            "strict_field_differences":differences,
            "scope":"EXACT original baseline and immediate after existing false consumed ACK; written BEFORE strict comparison ONCE; no normalization/healed sample"
        })).map_err(|e| e.to_string())?).map(|_| ()).map_err(|e| e.to_string())
    }
    fn failure(&self, error: &str) -> Result<(), String> {
        self.event(serde_json::json!({"phase":"strike-fatal","error":error}))?;
        // Separate partial/raw error evidence, NEVER overwrite the complete pair.
        artifacts::write_artifact(self.dir,"strike-costs-failure-available-raw.json",serde_json::to_vec_pretty(&serde_json::json!({
            "before_raw":self.baseline_raw,"last_raw":self.last_raw,"last_phase":self.last_phase,"error":error,
            "scope":"last acquisition may NOT be final after; raw retained even if malformed; no reconstructed endpoints"
        })).map_err(|e| e.to_string())?).map(|_| ()).map_err(|e| e.to_string())
    }
}
fn read(
    checkpoint: &Checkpoint,
    trace: &mut StrikeTrace<'_>,
    phase: &str,
) -> Result<Observed, String> {
    let raw = checkpoint
        .eval_string(STRIKE_OBSERVATION)?
        .ok_or("missing existing strike observation")?;
    trace.acquire(phase, raw)
}
fn arrow(checkpoint: &Checkpoint, trace: &mut StrikeTrace<'_>) -> Result<Observed, String> {
    let before = read(checkpoint, trace, "Arrow-before")?;
    trace.event(serde_json::json!({"phase":"Arrow-ONE-input-attempt","key":"ArrowRight"}))?;
    let after = wait_arrow(
        &before,
        || checkpoint.press_key("ArrowRight"),
        |frame| {
            checkpoint.wait_for_frame()?;
            read(
                checkpoint,
                trace,
                &format!("Arrow-pending-or-witness-frame-{frame}"),
            )
        },
    )?;
    trace.event(serde_json::json!({"phase":"Arrow-FIRST-real-identity-witness","before_palette":before.palette,"before_entity":before.entity,"after_palette":after.palette,"after_entity":after.entity}))?;
    Ok(after)
}

fn validate_geometry(facts: &Facts, phone: bool) -> Result<(), String> {
    let layout = &facts.effects.layout;
    if layout.mobile != phone
        || facts.effects.combat.presentation_busy
        || !layout.window.contains(&layout.stage)
        || !layout.window.contains(&layout.palette)
        || layout.panels.len() != 2
        || layout.logs.len() != 1
    {
        return Err("strike fixture has invalid viewport/layout/presentation".into());
    }
    for rect in layout
        .fighters
        .iter()
        .chain(layout.panels.iter().map(|p| &p.rect))
        .chain(layout.logs.iter())
    {
        if !layout.stage.contains(rect) || layout.palette.overlaps(rect) {
            return Err(
                "strike palette overlaps/escapes stage fighter, status or log geometry".into(),
            );
        }
    }
    if phone {
        let p = facts.phone.as_ref().ok_or("missing phone geometry")?;
        if facts.button_count != 3
            || p.visible_category_count != 5
            || p.open_category.as_deref() != Some("strikes")
            || p.open_action_ids != ["heavy-strike", "normal-strike", "quick-strike"]
            || p.targets.len() != 8
            || !p.fits_in_window
            || !p.min_target_size.is_finite()
            || p.min_target_size < 44.0
            || p.overlaps_status_panels
            || p.overlaps_fighter_region
            || p.overlaps_log_panel
        {
            return Err("phone strikes missing/overflowing/overlapping or below44px".into());
        }
        for (index, target) in p.targets.iter().enumerate() {
            if !layout.window.contains(target)
                || !layout.palette.contains(target)
                || target.width.min(target.height) < 44.0
                || p.targets
                    .iter()
                    .skip(index + 1)
                    .any(|other| target.overlaps(other))
            {
                return Err("phone strike/category target clipped, small or overlapping".into());
            }
        }
    } else if facts.button_count != 10
        || !facts.fits
        || facts.phone.is_some()
        || !layout.stage.contains(&layout.palette)
    {
        return Err("desktop strike banner missing/outside stage".into());
    }
    Ok(())
}

fn validate_texts(rows: &[(String, String)], phone: bool) -> Result<(), String> {
    if rows.len() != EXPECTED.len() {
        return Err("missing rendered strike text".into());
    }
    for ((id, text), (expected_id, chance, cost)) in rows.iter().zip(EXPECTED) {
        let expected = format!("{chance}% · -{cost}{}", if phone { " stamina" } else { "" });
        if id != expected_id || text != &expected {
            return Err(format!(
                "wrong rendered strike order/text: {id:?}/{text:?}, expected {expected_id:?}/{expected:?}"
            ));
        }
    }
    Ok(())
}
fn focus_until(
    checkpoint: &Checkpoint,
    id: &str,
    category: bool,
    trace: &mut StrikeTrace<'_>,
) -> Result<(), String> {
    for _ in 0..16 {
        let observed = read(checkpoint, trace, "seek-required-target")?;
        if observed
            .snapshot
            .focus
            .as_ref()
            .is_some_and(|f| f.focused_id == id && f.focused_is_category == category)
        {
            return Ok(());
        }
        arrow(checkpoint, trace)?;
    }
    Err(format!("could not restore/find real keyboard focus {id:?}"))
}

pub(super) fn exercise(
    checkpoint: &Checkpoint,
    viewport: &ViewportSpec,
    dir: &std::path::Path,
) -> Result<(), String> {
    let mut trace = StrikeTrace::new(dir)?;
    let result = exercise_recorded(checkpoint, viewport, dir, &mut trace);
    if let Err(error) = &result
        && let Err(flush) = trace.failure(error)
    {
        return Err(format!(
            "{error}; strike evidence flush ALSO failed: {flush}"
        ));
    }
    result
}
fn exercise_recorded(
    checkpoint: &Checkpoint,
    viewport: &ViewportSpec,
    dir: &std::path::Path,
    trace: &mut StrikeTrace<'_>,
) -> Result<(), String> {
    let phone = viewport.name == "phone";
    let before_observed = read(checkpoint, trace, "baseline-AS-ORIGINALLY-SAMPLED")?;
    let before = &before_observed.facts;
    let initial_focus = before
        .focus
        .as_ref()
        .ok_or("missing initial keyboard focus")?;
    send_command(
        checkpoint,
        serde_json::json!({"cmd":"setTimePaused", "paused":true}),
    )?;
    trace.event(serde_json::json!({"phase":"existing-true-command-consumed-ACK"}))?;
    if phone {
        if before
            .phone
            .as_ref()
            .and_then(|p| p.open_category.as_ref())
            .is_some()
        {
            return Err("original phone checks must finish with category closed".into());
        }
        send_command(
            checkpoint,
            serde_json::json!({"cmd":"pressActionCategory", "category":"strikes"}),
        )?;
        wait_for_open_category(checkpoint, "strikes")?;
        read(checkpoint, trace, "category-open-after-existing-wait")?;
    }
    focus_until(checkpoint, "quick-strike", false, trace)?;
    let mut rows = Vec::new();
    let mut samples = Vec::new();
    for (index, (id, _, _)) in EXPECTED.into_iter().enumerate() {
        if index > 0 {
            arrow(checkpoint, trace)?;
        }
        let observed = read(checkpoint, trace, "actual-cost-row-before-validation")?;
        let raw = observed.palette;
        let facts = observed.facts;
        validate_geometry(&facts, phone)?;
        if facts.effects.combat != before.effects.combat {
            return Err("strike evidence changed combat/owner/RNG state".into());
        }
        let focus = facts.focus.as_ref().ok_or("missing strike focus")?;
        if focus.focused_id != id
            || focus.focused_is_category
            || focus.focused_is_disabled
            || !focus.focus_marker_visible
        {
            return Err(format!(
                "strike real keyboard order/visibility mismatch: {focus:?}"
            ));
        }
        // Existing bridge reads the actual ActionCostOrReason Text subtree,
        // not a descriptor/constant copied by this scenario.
        rows.push((
            focus.focused_id.clone(),
            focus
                .focused_reason_text
                .clone()
                .ok_or("missing actual rendered cost text")?,
        ));
        samples.push(raw);
    }
    validate_texts(&rows, phone)?;
    let png = checkpoint.screenshot_png(viewport.width, viewport.height)?;
    let mut problems = Vec::new();
    check_screenshot_pixels(viewport, &png, &mut problems);
    if !problems.is_empty() {
        return Err(problems.join("; "));
    }
    artifacts::write_artifact(dir, "strike-costs.png", png).map_err(|e| e.to_string())?;
    artifacts::write_artifact(
        dir,
        "strike-costs-facts.json",
        serde_json::to_vec_pretty(&samples).map_err(|e| e.to_string())?,
    )
    .map_err(|e| e.to_string())?;
    artifacts::write_artifact(dir, "strike-costs-notes.log", format!(
        "#130 actual Text subtree, real keyboard order: {rows:?}\nFresh Voinicul atk4 vs opponent defense1:89/79/69%, costs7/9/11. Native mirror HUD80/70/60 is a DIFFERENT fixture.\nOriginal normal assertions/captures/baselines ran FIRST unchanged. PNG is separately named, not a baseline. Phone targets>=44/window/geometry/nonoverlap checked; owner/RNG/turn/presentation unchanged. Actual PNG inspection required; no claim of glyph raster acceptance from Text facts alone.\n"
    )).map_err(|e| e.to_string())?;
    if phone {
        send_command(
            checkpoint,
            serde_json::json!({"cmd":"pressActionCategory", "category":"strikes"}),
        )?;
        wait_for_closed_category(checkpoint)?;
        read(checkpoint, trace, "category-closed-after-existing-wait")?;
    }
    focus_until(
        checkpoint,
        &initial_focus.focused_id,
        initial_focus.focused_is_category,
        trace,
    )?;
    read(checkpoint, trace, "restore-before-false-command")?;
    send_command(
        checkpoint,
        serde_json::json!({"cmd":"setTimePaused", "paused":false}),
    )?;
    trace.event(serde_json::json!({"phase":"existing-false-command-consumed-ACK"}))?;
    finish_restore(&before_observed, trace, |trace| {
        read(checkpoint, trace, "FINAL-after-existing-false-ACK")
    })
}
fn finish_restore(
    before: &Observed,
    trace: &mut StrikeTrace<'_>,
    read_after: impl FnOnce(&mut StrikeTrace<'_>) -> Result<Observed, String>,
) -> Result<(), String> {
    let after = read_after(trace)?; // EXACTLY ONCE; no later healed endpoint API.
    trace.pair(before, &after)?; // Full literal/raw pair and diff BEFORE comparison.
    restore_exact(&before.facts, &after.facts)
}
fn restore_exact(before: &Facts, after: &Facts) -> Result<(), String> {
    if after.effects.combat != before.effects.combat
        || after.phone.as_ref().and_then(|p| p.open_category.as_ref())
            != before.phone.as_ref().and_then(|p| p.open_category.as_ref())
        || after.focus != before.focus
    {
        return Err("strike proof failed to restore original category/focus/combat state".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    // Synthetic producer-shaped counterexample, NOT recovered missing CI baseline.
    fn observation(id: Option<(&str, bool)>, entity: &str, marker: bool) -> Observed {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/caster-real-live-ambient.json"
        ))
        .unwrap();
        let mut palette = fixture["after"]["palette"].clone();
        palette["focus"] = id.map_or(serde_json::Value::Null, |(id,category)| serde_json::json!({"focused_id":id,"focused_is_category":category,"focused_is_disabled":false,"focused_reason_text":null,"focus_marker_visible":marker}));
        decode_observed(&serde_json::json!({"palette":palette.to_string(),"a11y":serde_json::json!({"focused_entity":entity}).to_string()}).to_string()).unwrap()
    }
    #[test]
    fn strike_local_arrow_marker_change_is_pending_until_real_identity_movement() {
        let before = observation(Some(("movement", true)), "category-movement", false);
        let keys = std::cell::Cell::new(0);
        let polls = std::cell::Cell::new(0);
        let after = wait_arrow(
            &before,
            || {
                keys.set(keys.get() + 1);
                Ok(())
            },
            |frame| {
                polls.set(polls.get() + 1);
                Ok(if frame == 0 {
                    observation(Some(("movement", true)), "category-movement", true)
                } else {
                    observation(Some(("utility", true)), "category-utility", true)
                })
            },
        )
        .unwrap();
        assert_eq!(
            after.facts.focus.as_ref().unwrap().focused_id,
            "utility",
            "same-identity marker change released Arrow before consumed"
        );
        assert_eq!((keys.get(), polls.get()), (1, 2));
    }
    #[test]
    fn strike_local_arrow_unrelated_changes_and_rebuilt_same_id_are_not_witnesses() {
        let before = observation(Some(("quick-strike", false)), "old-entity", false);
        let keys = std::cell::Cell::new(0);
        let polls = std::cell::Cell::new(0);
        let after = wait_arrow(
            &before,
            || {
                keys.set(keys.get() + 1);
                Ok(())
            },
            |frame| {
                polls.set(polls.get() + 1);
                let mut value = serde_json::from_str::<serde_json::Value>(&before.raw).unwrap();
                let mut palette = before.palette.clone();
                palette["focus"]["focus_marker_visible"] = serde_json::json!(true);
                palette["focus"]["focused_reason_text"] =
                    serde_json::json!("caption changes, NOT navigation");
                palette["effects"]["next_roll"] = serde_json::json!(frame % 100);
                palette["effects"]["layout"]["palette"]["x"] = serde_json::json!(100 + frame);
                value["palette"] = serde_json::json!(palette.to_string());
                value["a11y"] = serde_json::json!(
                    serde_json::json!({"focused_entity":"rebuilt-entity-same-id"}).to_string()
                );
                if frame < 4 {
                    decode_observed(&value.to_string())
                } else {
                    Ok(observation(
                        Some(("normal-strike", false)),
                        "actual-next-entity",
                        true,
                    ))
                }
            },
        )
        .unwrap();
        assert_eq!((keys.get(), polls.get()), (1, 5));
        assert_eq!(
            after.facts.focus.as_ref().unwrap().focused_id,
            "normal-strike"
        );
    }
    #[test]
    fn strike_local_arrow_pause_none_requires_real_entity_change_in_both_directions() {
        for (before, after) in [
            (
                observation(Some(("special", true)), "category", true),
                observation(None, "pause", true),
            ),
            (
                observation(None, "pause", true),
                observation(Some(("strikes", true)), "category", true),
            ),
            (
                observation(None, "pause", true),
                observation(None, "another-non-palette-control", true),
            ),
            (
                observation(Some(("same-id", true)), "entity", true),
                observation(Some(("same-id", false)), "next-entity", true),
            ),
        ] {
            let after_raw = after.raw;
            let polls = std::cell::Cell::new(0);
            wait_arrow(
                &before,
                || Ok(()),
                |frame| {
                    polls.set(polls.get() + 1);
                    if frame == 0 {
                        let mut raw =
                            serde_json::from_str::<serde_json::Value>(&after_raw).unwrap();
                        raw["a11y"] = serde_json::json!(
                            serde_json::json!({"focused_entity":before.entity}).to_string()
                        );
                        // Only the nonpalette branch must wait for actual entity.
                        if before.snapshot.focus.is_none() || after.snapshot.focus.is_none() {
                            return decode_observed(&raw.to_string());
                        }
                    }
                    decode_observed(&after_raw)
                },
            )
            .unwrap();
            assert_eq!(
                polls.get(),
                if before.snapshot.focus.is_none() || after.snapshot.focus.is_none() {
                    2
                } else {
                    1
                }
            );
        }
    }
    #[test]
    fn strike_local_arrow_unchanged_identity_times_out_once_and_rejects_bad_schema() {
        for before in [
            observation(Some(("movement", true)), "category", false),
            observation(None, "pause", true),
        ] {
            let (keys, polls) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
            let error = wait_arrow(
                &before,
                || {
                    keys.set(keys.get() + 1);
                    Ok(())
                },
                |_| {
                    polls.set(polls.get() + 1);
                    decode_observed(&before.raw)
                },
            )
            .err()
            .unwrap();
            assert!(error.contains("120"));
            assert_eq!((keys.get(), polls.get()), (1, FOCUS_SETTLE_MAX_FRAMES));
        }
        let before = observation(Some(("movement", true)), "category", true);
        for bad in [
            serde_json::Value::Null,
            serde_json::json!(""),
            serde_json::json!(5),
        ] {
            let mut pair = serde_json::from_str::<serde_json::Value>(&before.raw).unwrap();
            pair["a11y"] = serde_json::json!(serde_json::json!({"focused_entity":bad}).to_string());
            let (keys, polls) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
            assert!(
                wait_arrow(
                    &before,
                    || {
                        keys.set(keys.get() + 1);
                        Ok(())
                    },
                    |_| {
                        polls.set(polls.get() + 1);
                        decode_observed(&pair.to_string())
                    }
                )
                .is_err()
            );
            assert_eq!((keys.get(), polls.get()), (1, 1));
        }
        for path in [
            "/focused_id",
            "/focused_is_category",
            "/focused_is_disabled",
            "/focus_marker_visible",
        ] {
            let mut pair = serde_json::from_str::<serde_json::Value>(&before.raw).unwrap();
            let mut palette = before.palette.clone();
            *palette["focus"].pointer_mut(path).unwrap() = serde_json::Value::Null;
            pair["palette"] = serde_json::json!(palette.to_string());
            assert!(decode_observed(&pair.to_string()).is_err(), "{path}");
        }
    }
    fn trace_dir(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("rff-strike-{}-{name}", std::process::id()));
        if dir.exists() {
            std::fs::remove_dir_all(&dir).unwrap();
        }
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
    #[test]
    fn strike_local_full_final_mismatch_is_once_raw_pair_retained_healthy_unread() {
        for (index, (path, value)) in [
            (
                "/effects/owner_checkpoint",
                serde_json::json!("different-owner"),
            ),
            ("/effects/rng_word_pos", serde_json::json!("123")),
            ("/effects/next_roll", serde_json::json!(99)),
            ("/effects/turn", serde_json::json!("Enemy")),
            ("/effects/presentation_busy", serde_json::json!(true)),
            ("/phone/open_category", serde_json::json!("strikes")),
            ("/focus/focused_id", serde_json::json!("utility")),
            ("/focus/focused_is_category", serde_json::json!(false)),
            ("/focus/focused_is_disabled", serde_json::json!(true)),
            (
                "/focus/focused_reason_text",
                serde_json::json!("different-reason"),
            ),
            ("/focus/focus_marker_visible", serde_json::json!(false)),
        ]
        .into_iter()
        .enumerate()
        {
            let dir = trace_dir(&format!("final-{index}"));
            let mut trace = StrikeTrace::new(&dir).unwrap();
            let mut baseline = observation(Some(("movement", true)), "category", true);
            if path == "/phone/open_category" {
                let mut palette = baseline.palette.clone();
                // Typed synthetic phone endpoint; geometry is not the final comparator.
                palette["phone"] = serde_json::json!({"visible_category_count":5,"open_category":null,"open_action_ids":[],"targets":[],"fits_in_window":true,"min_target_size":56.,"overlaps_status_panels":false,"overlaps_fighter_region":false,"overlaps_log_panel":false});
                let mut pair = serde_json::from_str::<serde_json::Value>(&baseline.raw).unwrap();
                pair["palette"] = serde_json::json!(palette.to_string());
                baseline = decode_observed(&pair.to_string()).unwrap();
            }
            let before = trace
                .acquire("baseline-AS-ORIGINALLY-SAMPLED", baseline.raw.clone())
                .unwrap();
            let mut palette = baseline.palette.clone();
            *palette.pointer_mut(path).unwrap() = value;
            let mut bad = serde_json::from_str::<serde_json::Value>(&baseline.raw).unwrap();
            bad["palette"] = serde_json::json!(palette.to_string());
            let mut available = [bad.to_string(), baseline.raw.clone()].into_iter();
            let reads = std::cell::Cell::new(0);
            let error = finish_restore(&before, &mut trace, |trace| {
                reads.set(reads.get() + 1);
                trace.acquire("FINAL-after-existing-false-ACK", available.next().unwrap())
            })
            .unwrap_err();
            trace.failure(&error).unwrap();
            assert!(error.contains("restore original"));
            assert_eq!(reads.get(), 1);
            assert_eq!(available.next(), Some(baseline.raw)); // healthy future UNREAD by production helper
            let pair: serde_json::Value = serde_json::from_slice(
                &std::fs::read(dir.join("strike-costs-restore-pair.json")).unwrap(),
            )
            .unwrap();
            assert_eq!(pair["before_raw"], before.raw);
            assert_eq!(pair["after_raw"], bad.to_string());
            assert_eq!(
                pair["strict_field_differences"].as_array().unwrap().len(),
                1
            );
            assert_eq!(pair["strict_field_differences"][0]["field"], path);
            std::fs::remove_dir_all(dir).unwrap();
        }
    }
    #[test]
    fn strike_local_malformed_raw_survives_before_decode_and_error_flush() {
        let dir = trace_dir("bad-raw");
        let mut trace = StrikeTrace::new(&dir).unwrap();
        let baseline = observation(Some(("movement", true)), "category", true);
        trace
            .acquire("baseline-AS-ORIGINALLY-SAMPLED", baseline.raw.clone())
            .unwrap();
        let error = trace
            .acquire("Arrow-frame-FIRST-bad", "NOT JSON".into())
            .err()
            .unwrap();
        trace.failure(&error).unwrap();
        let lines = std::fs::read_to_string(dir.join("strike-costs-chronology.jsonl")).unwrap();
        let records: Vec<serde_json::Value> = lines
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        assert!(records.iter().any(|r| r["raw_before_decode"] == "NOT JSON"));
        let raw: serde_json::Value = serde_json::from_slice(
            &std::fs::read(dir.join("strike-costs-failure-available-raw.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(raw["before_raw"], baseline.raw);
        assert_eq!(raw["last_raw"], "NOT JSON");
        std::fs::remove_dir_all(dir).unwrap();
    }
    fn rows(phone: bool) -> Vec<(String, String)> {
        EXPECTED
            .into_iter()
            .map(|(id, hit, cost)| {
                (
                    id.into(),
                    format!("{hit}% · -{cost}{}", if phone { " stamina" } else { "" }),
                )
            })
            .collect()
    }
    #[test]
    fn exact_rendered_rows_accept_only_fixture_chances_costs_and_order() {
        for phone in [false, true] {
            let good = rows(phone);
            assert!(validate_texts(&good, phone).is_ok());
            let mut missing = good.clone();
            missing.pop();
            assert!(validate_texts(&missing, phone).is_err());
            let mut swapped = good.clone();
            swapped.swap(0, 1);
            assert!(validate_texts(&swapped, phone).is_err());
            for wrong in [
                String::new(),
                good[0].1.replace("-7", "-5"),
                good[0].1.replace("89%", "80%"),
                good[0].1.replace("-7", "-9"),
                "Lovitură iute".into(),
            ] {
                let mut bad = good.clone();
                bad[0].1 = wrong;
                assert!(validate_texts(&bad, phone).is_err());
            }
        }
    }
    #[test]
    fn phone_geometry_rejects_overflow_small_targets_and_overlap() {
        fn fixture() -> Facts {
            let rect = |x, y, width, height| serde_json::json!({"x":x,"y":y,"width":width,"height":height});
            serde_json::from_value(serde_json::json!({
                "button_count":3,"fits":false,"focus":null,
                "phone": {
                    "visible_category_count":5,"open_category":"strikes",
                    "open_action_ids":["heavy-strike","normal-strike","quick-strike"],
                    "targets":[rect(16.,708.,110.,56.),rect(140.,708.,110.,56.),rect(264.,708.,110.,56.),rect(16.,772.,65.2,56.),rect(89.2,772.,65.2,56.),rect(162.4,772.,65.2,56.),rect(235.6,772.,65.2,56.),rect(308.8,772.,65.2,56.)],
                    "fits_in_window":true,"min_target_size":56.,
                    "overlaps_status_panels":false,"overlaps_fighter_region":false,"overlaps_log_panel":false
                },
                "effects": {
                    "owner_checkpoint":"empty","rng_word_pos":"0","next_roll":7,"turn":"Player","presentation_busy":false,
                    "layout": {
                        "mobile":true,"window":rect(0.,0.,390.,844.),"stage":rect(0.,275.75,390.,292.5),"palette":rect(16.,708.,358.,120.),
                        "panels":[{"rect":rect(12.,288.,150.,134.)},{"rect":rect(228.,288.,150.,112.)}],
                        "logs":[rect(12.,372.,366.,48.)],"fighters":[rect(141.,428.,78.,78.),rect(209.,428.,78.,78.)]
                    }
                }
            })).unwrap()
        }
        assert!(validate_geometry(&fixture(), true).is_ok());
        let mut outside = fixture();
        outside.phone.as_mut().unwrap().targets[0].y = 830.;
        assert!(validate_geometry(&outside, true).is_err());
        let mut small = fixture();
        small.phone.as_mut().unwrap().targets[0].height = 43.;
        assert!(validate_geometry(&small, true).is_err());
        let mut overlap = fixture();
        overlap.phone.as_mut().unwrap().targets[1].x = 16.;
        assert!(validate_geometry(&overlap, true).is_err());
        let mut missing = fixture();
        missing.phone.as_mut().unwrap().open_action_ids.pop();
        assert!(validate_geometry(&missing, true).is_err());
        let mut wrong_claim = fixture();
        wrong_claim.phone.as_mut().unwrap().fits_in_window = false;
        assert!(validate_geometry(&wrong_claim, true).is_err());
        let mut collision = fixture();
        collision.effects.layout.palette.y = 428.;
        assert!(validate_geometry(&collision, true).is_err());
    }
}
