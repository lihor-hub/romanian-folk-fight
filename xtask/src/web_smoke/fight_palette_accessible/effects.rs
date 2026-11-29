//! Additive #162 evidence in the existing fresh desktop/phone sessions.
//! Called only after the original normal assertions and baseline comparison.
use super::*;

#[derive(serde::Deserialize, Debug, Clone, PartialEq)]
struct RectFact {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}
impl RectFact {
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
#[derive(serde::Deserialize, Debug, Clone, PartialEq)]
struct PanelFact {
    side: String,
    rect: RectFact,
}
#[derive(serde::Deserialize, Debug, Clone, PartialEq)]
struct LayoutFact {
    mobile: bool,
    stage: RectFact,
    window: RectFact,
    palette: RectFact,
    panels: Vec<PanelFact>,
    logs: Vec<RectFact>,
    fighters: [RectFact; 2],
}
#[derive(serde::Deserialize, Debug, Clone, PartialEq)]
struct RowFact {
    instance: u64,
    side: String,
    rect: RectFact,
    fully_visible: bool,
    action_like: bool,
}
#[derive(serde::Deserialize, Debug, Clone, PartialEq)]
struct TextFact {
    instance: Option<u64>,
    side: String,
    kind: String,
    text: String,
    font_px: f32,
    glyph_count: usize,
    alpha: f32,
    rect: RectFact,
    fully_visible: bool,
}
#[derive(serde::Deserialize, Debug, Clone, PartialEq)]
pub(super) struct EffectSnapshot {
    owner_checkpoint: String,
    rng_word_pos: String,
    next_roll: u32,
    turn: String,
    presentation_busy: bool,
    layout: LayoutFact,
    rows: Vec<RowFact>,
    texts: Vec<TextFact>,
    phone_strip: Option<RectFact>,
    strip_ready: bool,
    needs_details: bool,
}
impl EffectSnapshot {
    fn same_state(&self, other: &Self) -> bool {
        self.owner_checkpoint == other.owner_checkpoint
            && self.rng_word_pos == other.rng_word_pos
            && self.next_roll == other.next_roll
            && self.turn == other.turn
            && self.presentation_busy == other.presentation_busy
    }
}

const EXPECTED: &[(&str, &str, &str)] = &[
    ("Player", "[]", "Apărare · 1 acțiune"),
    ("Player", "-", "Imobilizat · 3 acțiuni"),
    ("Enemy", "+", "Avânt · 3 acțiuni"),
];
const EFFECT_REASON: &str = "Efect: mișcare blocată.";

fn validate(facts: &EffectSnapshot, phone: bool) -> Result<(), String> {
    let mut problems = Vec::new();
    let layout = &facts.layout;
    if layout.mobile != phone || facts.rows.len() != EXPECTED.len() || facts.presentation_busy {
        problems.push(
            "wrong viewport, missing fixture instances, or non-quiescent presentation".to_string(),
        );
    }
    let ids: std::collections::HashSet<_> = facts.rows.iter().map(|row| row.instance).collect();
    if ids.len() != EXPECTED.len() {
        problems.push("duplicate/missing summary instance identity".into());
    }
    for (index, row) in facts.rows.iter().enumerate() {
        if facts
            .rows
            .iter()
            .skip(index + 1)
            .any(|other| row.rect.overlaps(&other.rect))
        {
            problems.push("summary rows overlap each other".into());
        }
    }
    for (side, shape, line) in EXPECTED {
        let labels: Vec<_> = facts
            .texts
            .iter()
            .filter(|text| {
                text.side == *side && text.kind == "label-duration" && text.text == *line
            })
            .collect();
        if labels.len() != 1 {
            problems.push(format!(
                "expected one actual {side} label/duration {line:?}, got {}",
                labels.len()
            ));
            continue;
        }
        let label = labels[0];
        let row = facts
            .rows
            .iter()
            .find(|row| Some(row.instance) == label.instance && row.side == *side);
        let shape_count = facts
            .texts
            .iter()
            .filter(|text| {
                text.instance == label.instance
                    && text.side == *side
                    && text.kind == "shape"
                    && text.text == *shape
            })
            .count();
        if row.is_none() || shape_count != 1 {
            problems.push(format!(
                "missing row or paired shape {shape:?} for {line:?}"
            ));
        }
    }
    let expected_texts = EXPECTED.len() * 2 + if phone { 2 } else { 0 };
    if facts.texts.len() != expected_texts {
        problems.push(format!(
            "got {} text parts, expected {expected_texts}",
            facts.texts.len()
        ));
    }
    for text in &facts.texts {
        if !text.fully_visible
            || !text.font_px.is_finite()
            || text.font_px < 13.0
            || text.glyph_count == 0
            || !text.alpha.is_finite()
            || text.alpha < 0.99
            || !layout.window.contains(&text.rect)
        {
            problems.push(format!(
                "unreadable/unrendered/clipped actual text: {text:?}"
            ));
        }
        if let Some(instance) = text.instance {
            if !facts.rows.iter().any(|row| {
                row.instance == instance && row.side == text.side && row.rect.contains(&text.rect)
            }) {
                problems.push(format!("text escapes its owning row: {text:?}"));
            }
        }
    }
    for row in &facts.rows {
        if !row.fully_visible || row.action_like || !layout.window.contains(&row.rect) {
            problems.push(format!("not a visible read-only row: {row:?}"));
        }
        if layout.palette.overlaps(&row.rect)
            || layout
                .fighters
                .iter()
                .any(|fighter| fighter.overlaps(&row.rect))
        {
            problems.push(format!("summary overlaps palette/fighter region: {row:?}"));
        }
    }
    if phone {
        let strip = facts.phone_strip.as_ref();
        if !facts.strip_ready || facts.needs_details || strip.is_none() {
            problems
                .push("normal 390×844 fixture must show the regular strip, not fallback".into());
        }
        if let Some(strip) = strip {
            if !layout.window.contains(strip)
                || layout.stage.overlaps(strip)
                || layout.palette.overlaps(strip)
            {
                problems.push(format!("phone strip leaves free window band: {strip:?}"));
            }
            if facts.rows.iter().any(|row| !strip.contains(&row.rect))
                || facts.texts.iter().any(|text| !strip.contains(&text.rect))
            {
                problems.push("phone row/shape/label/duration/header escapes strip".into());
            }
        }
        for (side, label) in [("Player", "Tu"), ("Enemy", "Adversar")] {
            if facts
                .texts
                .iter()
                .filter(|text| text.kind == "owner" && text.side == side && text.text == label)
                .count()
                != 1
            {
                problems.push(format!("missing actual owner context {label:?}"));
            }
        }
        // Existing phone status/log geometry (#143) is intentionally untouched;
        // only the new regular strip must avoid the arena/palette/window edges.
    } else {
        if layout.panels.len() != 2 || layout.logs.len() != 1 {
            problems.push("desktop must retain two fighter cards and one live log".into());
        }
        for row in &facts.rows {
            if !layout
                .panels
                .iter()
                .any(|panel| panel.side == row.side && panel.rect.contains(&row.rect))
            {
                problems.push(format!("desktop row is outside its owner's card: {row:?}"));
            }
        }
        for rect in layout
            .panels
            .iter()
            .map(|panel| &panel.rect)
            .chain(layout.logs.iter())
        {
            if !layout.stage.contains(rect)
                || rect.overlaps(&layout.palette)
                || layout.fighters.iter().any(|fighter| fighter.overlaps(rect))
            {
                problems.push(format!(
                    "full desktop card/log escapes stage or overlaps palette/fighter: {rect:?}"
                ));
            }
        }
        for log in &layout.logs {
            if layout.panels.iter().any(|panel| log.overlaps(&panel.rect)) {
                problems.push("desktop live log overlaps expanded fighter card".into());
            }
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("\n  - "))
    }
}

fn snapshot(checkpoint: &Checkpoint) -> Result<EffectSnapshot, String> {
    read_palette(checkpoint)?
        .and_then(|palette| palette.effects)
        .ok_or_else(|| "existing palette bridge has no #162 effect evidence".to_string())
}

pub(super) fn exercise(
    checkpoint: &Checkpoint,
    viewport: &ViewportSpec,
    dir: &std::path::Path,
) -> Result<(), String> {
    send_command(
        checkpoint,
        serde_json::json!({"cmd":"setTimePaused", "paused":true}),
    )?;
    let before = snapshot(checkpoint)?;
    send_command(checkpoint, serde_json::json!({"cmd":"seedEffectFixture"}))?;
    let phone = viewport.name == "phone";
    if phone {
        send_command(
            checkpoint,
            serde_json::json!({"cmd":"pressActionCategory", "category":"movement"}),
        )?;
        wait_for_open_category(checkpoint, "movement")?;
    }
    let mut ready = None;
    let mut last_error = String::new();
    for _ in 0..FOCUS_SETTLE_MAX_FRAMES {
        checkpoint.wait_for_frame()?;
        let candidate = snapshot(checkpoint)?;
        match validate(&candidate, phone) {
            Ok(()) => {
                ready = Some(candidate);
                break;
            }
            Err(error) => last_error = error,
        }
    }
    let seeded = ready.ok_or_else(|| {
        format!("effect fixture did not reach real rendered geometry: {last_error}")
    })?;
    if seeded.layout.window.width != viewport.width as f32
        || seeded.layout.window.height != viewport.height as f32
    {
        return Err(
            "fixture viewport telemetry does not match the actual requested screenshot dimensions"
                .into(),
        );
    }
    if before.rng_word_pos != seeded.rng_word_pos
        || before.next_roll != seeded.next_roll
        || before.turn != seeded.turn
        || seeded.presentation_busy
    {
        return Err("static fixture changed RNG/turn/presentation".into());
    }
    // StepBack was enabled in the original state: its new disablement must be
    // the effect, not the fight's existing close-range StepForward exception.
    let mut focused = read_palette(checkpoint)?;
    for _ in 0..(EXPECTED_DESKTOP_TAB_ORDER.len() + EXPECTED_PHONE_CATEGORY_ORDER.len() + 2) {
        if focused
            .as_ref()
            .and_then(|snapshot| snapshot.focus.as_ref())
            .is_some_and(|focus| focus.focused_id == "step-back" && !focus.focused_is_category)
        {
            break;
        }
        focused = Some(press_key_and_wait_for_change(checkpoint, "ArrowRight")?);
    }
    let focus = focused
        .and_then(|snapshot| snapshot.focus)
        .ok_or_else(|| "no fixture action focus".to_string())?;
    if focus.focused_id != "step-back"
        || !focus.focused_is_disabled
        || !focus.focus_marker_visible
        || focus.focused_reason_text.as_deref() != Some(EFFECT_REASON)
    {
        return Err(format!(
            "effect-restricted StepBack reason/focus was not rendered: {focus:?}"
        ));
    }
    let after_enter = press_key_and_settle(checkpoint, "Enter", ENTER_SETTLE_FRAMES)?;
    if after_enter.focus.as_ref() != Some(&focus) {
        return Err("disabled effect action changed focus on Enter".into());
    }
    let after = snapshot(checkpoint)?;
    validate(&after, phone)?;
    if !seeded.same_state(&after) {
        return Err(
            "UI inspection/disabled activation advanced effect owner/RNG/turn/presentation".into(),
        );
    }
    let (status, png, readiness) = wait_for_readiness(checkpoint, viewport)?;
    if !readiness.reached_screen || !readiness.stabilized {
        return Err("effect fixture PNG failed the existing stability contract".into());
    }
    let mut problems = Vec::new();
    check_no_console_or_page_errors(&status, &mut problems);
    check_required_assets(&status, &mut problems);
    check_no_unexpected_scroll(viewport, &status, &mut problems);
    check_screenshot_pixels(viewport, &png, &mut problems);
    if !problems.is_empty() {
        return Err(problems.join("\n"));
    }
    let captured = snapshot(checkpoint)?;
    validate(&captured, phone)?;
    if !seeded.same_state(&captured) {
        return Err("screenshot capture advanced authoritative state".into());
    }
    artifacts::write_artifact(dir, "effect-fixture.png", &png)
        .map_err(|error| error.to_string())?;
    let raw = checkpoint
        .eval_string(&format!("localStorage.getItem('{REVIEW_PALETTE_KEY}')"))?
        .ok_or_else(|| "missing capture facts".to_string())?;
    artifacts::write_artifact(dir, "effect-fixture-facts.json", raw)
        .map_err(|error| error.to_string())?;
    artifacts::write_artifact(dir, "effect-fixture-notes.log", format!("Guard+movement-lock+buff; actual text/font≥13/glyph/clip/owner geometry validated.\nStepBack effect reason + disabled Enter retained owner/RNG/turn/presentation.\nOriginal baseline captured/asserted/compared before this separately named PNG.\nViewport {}×{} DPR1; inspect actual PNG before merge.\n", viewport.width, viewport.height)).map_err(|error| error.to_string())?;
    send_command(
        checkpoint,
        serde_json::json!({"cmd":"setTimePaused", "paused":false}),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn rect(x: f32, y: f32, width: f32, height: f32) -> RectFact {
        RectFact {
            x,
            y,
            width,
            height,
        }
    }
    fn fixture() -> EffectSnapshot {
        let mut rows = Vec::new();
        let mut texts = Vec::new();
        for (index, (side, shape, label)) in EXPECTED.iter().enumerate() {
            let instance = index as u64 + 1;
            let x = if *side == "Player" { 30.0 } else { 950.0 };
            let y = if index == 1 { 80.0 } else { 50.0 };
            rows.push(RowFact {
                instance,
                side: side.to_string(),
                rect: rect(x, y, 220.0, 18.0),
                fully_visible: true,
                action_like: false,
            });
            for (kind, text, part_rect) in [
                ("shape", *shape, rect(x + 1.0, y + 1.0, 12.0, 16.0)),
                ("label-duration", *label, rect(x + 22.0, y, 150.0, 16.0)),
            ] {
                texts.push(TextFact {
                    instance: Some(instance),
                    side: side.to_string(),
                    kind: kind.into(),
                    text: text.into(),
                    font_px: 13.0,
                    glyph_count: 1,
                    alpha: 1.0,
                    rect: part_rect,
                    fully_visible: true,
                });
            }
        }
        EffectSnapshot {
            owner_checkpoint: "state-only".into(),
            rng_word_pos: "0".into(),
            next_roll: 42,
            turn: "Player".into(),
            presentation_busy: false,
            layout: LayoutFact {
                mobile: false,
                stage: rect(0.0, 0.0, 1200.0, 900.0),
                window: rect(0.0, 0.0, 1200.0, 900.0),
                palette: rect(8.0, 380.0, 220.0, 500.0),
                panels: vec![
                    PanelFact {
                        side: "Player".into(),
                        rect: rect(10.0, 10.0, 260.0, 180.0),
                    },
                    PanelFact {
                        side: "Enemy".into(),
                        rect: rect(930.0, 10.0, 260.0, 150.0),
                    },
                ],
                logs: vec![rect(890.0, 180.0, 300.0, 100.0)],
                fighters: [
                    rect(400.0, 300.0, 140.0, 300.0),
                    rect(650.0, 300.0, 140.0, 300.0),
                ],
            },
            rows,
            texts,
            phone_strip: None,
            strip_ready: true,
            needs_details: false,
        }
    }
    #[test]
    fn effect_fixture_requires_actual_glyphs_legibility_duration_and_clip_facts() {
        let valid = fixture();
        assert!(validate(&valid, false).is_ok());
        for defect in 0..6 {
            let mut bad = valid.clone();
            match defect {
                0 => bad.texts[0].glyph_count = 0,
                1 => bad.texts[0].fully_visible = false,
                2 => bad.texts[1].text = "Apărare".into(),
                3 => bad.texts[0].font_px = 12.0,
                4 => bad.rows[0].action_like = true,
                _ => bad.texts[0].alpha = 0.5,
            };
            assert!(
                validate(&bad, false).is_err(),
                "defect {defect} must not pass"
            );
        }
    }
    #[test]
    fn effect_fixture_rejects_log_overlap_wrong_owner_and_palette_collision() {
        let valid = fixture();
        for defect in 0..3 {
            let mut bad = valid.clone();
            match defect {
                0 => bad.layout.logs[0].y = 100.0,
                1 => bad.rows[0].side = "Enemy".into(),
                _ => bad.layout.palette = bad.rows[0].rect.clone(),
            };
            assert!(validate(&bad, false).is_err());
        }
    }
    #[test]
    fn effect_fixture_phone_requires_real_owner_context_and_normal_free_band_not_fallback() {
        let mut valid = fixture();
        valid.layout.mobile = true;
        valid.layout.window = rect(0.0, 0.0, 390.0, 844.0);
        valid.layout.stage = rect(0.0, 250.0, 390.0, 300.0);
        valid.layout.palette = rect(8.0, 700.0, 374.0, 136.0);
        valid.layout.fighters = [
            rect(100.0, 380.0, 60.0, 160.0),
            rect(230.0, 380.0, 60.0, 160.0),
        ];
        valid.phone_strip = Some(rect(8.0, 560.0, 374.0, 112.0));
        for row in &mut valid.rows {
            let x = if row.side == "Player" { 16.0 } else { 204.0 };
            let y = if row.instance == 2 { 616.0 } else { 588.0 };
            row.rect = rect(x, y, 170.0, 18.0);
            for text in valid
                .texts
                .iter_mut()
                .filter(|text| text.instance == Some(row.instance))
            {
                text.rect = if text.kind == "shape" {
                    rect(x + 1.0, y + 1.0, 12.0, 16.0)
                } else {
                    rect(x + 22.0, y, 146.0, 16.0)
                };
            }
        }
        for (side, label, x) in [("Player", "Tu", 16.0), ("Enemy", "Adversar", 204.0)] {
            valid.texts.push(TextFact {
                instance: None,
                side: side.into(),
                kind: "owner".into(),
                text: label.into(),
                font_px: 13.0,
                glyph_count: 2,
                alpha: 1.0,
                rect: rect(x, 564.0, 170.0, 16.0),
                fully_visible: true,
            });
        }
        assert!(validate(&valid, true).is_ok());
        let mut bad = valid.clone();
        bad.needs_details = true;
        assert!(validate(&bad, true).is_err());
        let mut bad = valid.clone();
        bad.phone_strip.as_mut().unwrap().y = 540.0;
        assert!(validate(&bad, true).is_err());
        let mut bad = valid;
        bad.texts.pop();
        assert!(validate(&bad, true).is_err());
    }

    #[test]
    fn effect_fixture_inertness_includes_renewal_checkpoint_and_next_rng() {
        let valid = fixture();
        assert!(valid.same_state(&valid));
        let mut bad = valid.clone();
        bad.owner_checkpoint.push_str("renewed");
        assert!(!valid.same_state(&bad));
        let mut bad = valid.clone();
        bad.next_roll += 1;
        assert!(!valid.same_state(&bad));
    }
}
