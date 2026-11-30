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
fn read(checkpoint: &Checkpoint) -> Result<(serde_json::Value, Facts), String> {
    let raw = checkpoint
        .eval_string(&format!("localStorage.getItem('{REVIEW_PALETTE_KEY}')"))?
        .ok_or("missing existing palette facts")?;
    let json: serde_json::Value = serde_json::from_str(&raw).map_err(|e| e.to_string())?;
    let facts = serde_json::from_value(json.clone()).map_err(|e| e.to_string())?;
    Ok((json, facts))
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
fn focus_until(checkpoint: &Checkpoint, id: &str, category: bool) -> Result<(), String> {
    for _ in 0..16 {
        if read_palette(checkpoint)?
            .and_then(|p| p.focus)
            .is_some_and(|f| f.focused_id == id && f.focused_is_category == category)
        {
            return Ok(());
        }
        press_key_and_wait_for_change(checkpoint, "ArrowRight")?;
    }
    Err(format!("could not restore/find real keyboard focus {id:?}"))
}

pub(super) fn exercise(
    checkpoint: &Checkpoint,
    viewport: &ViewportSpec,
    dir: &std::path::Path,
) -> Result<(), String> {
    let phone = viewport.name == "phone";
    let (_, before) = read(checkpoint)?;
    let initial_focus = before
        .focus
        .as_ref()
        .ok_or("missing initial keyboard focus")?;
    send_command(
        checkpoint,
        serde_json::json!({"cmd":"setTimePaused", "paused":true}),
    )?;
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
    }
    focus_until(checkpoint, "quick-strike", false)?;
    let mut rows = Vec::new();
    let mut samples = Vec::new();
    for (index, (id, _, _)) in EXPECTED.into_iter().enumerate() {
        if index > 0 {
            press_key_and_wait_for_change(checkpoint, "ArrowRight")?;
        }
        let (raw, facts) = read(checkpoint)?;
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
    }
    focus_until(
        checkpoint,
        &initial_focus.focused_id,
        initial_focus.focused_is_category,
    )?;
    send_command(
        checkpoint,
        serde_json::json!({"cmd":"setTimePaused", "paused":false}),
    )?;
    let (_, after) = read(checkpoint)?;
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
