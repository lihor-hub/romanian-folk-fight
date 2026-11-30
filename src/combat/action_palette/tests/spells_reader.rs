use super::*;
#[path = "spells_reader_clamp.rs"]
mod clamp;
#[path = "spells_reader_lifecycle.rs"]
mod lifecycle;
#[path = "spells_reader_pointer_freeze.rs"]
mod pointer_freeze;
#[path = "spells_reader_reach.rs"]
mod reach;

fn log_text(app: &App, root: Entity) -> (Entity, String) {
    let texts = text_descendants(app, root);
    assert_eq!(texts.len(), 1);
    (
        texts[0],
        app.world().get::<Text>(texts[0]).unwrap().0.clone(),
    )
}
fn physical_view(app: &App, viewport: Entity) -> Rect {
    Rect::from_center_size(
        app.world()
            .get::<UiGlobalTransform>(viewport)
            .unwrap()
            .translation,
        app.world().get::<ComputedNode>(viewport).unwrap().size(),
    )
}
fn visible_reference(app: &App, text: Entity, viewport: Entity) -> (usize, usize, usize, f32) {
    crate::combat::hud::log_glyph_anchor(
        app.world().get::<ComputedNode>(text).unwrap(),
        app.world().get::<UiGlobalTransform>(text).unwrap(),
        app.world().get::<bevy::text::TextLayoutInfo>(text).unwrap(),
        app.world()
            .get::<bevy::text::ComputedTextBlock>(text)
            .unwrap(),
        physical_view(app, viewport),
        None,
    )
    .expect("actual visible shaped glyph/UTF-8 cluster anchor")
}

fn register_resize(app: &mut App) {
    crate::core::register_layout_probe_resize(app);
    app.add_systems(
        Update,
        (
            crate::combat::hud::apply_letterbox_to_hud_root,
            crate::combat::hud::apply_responsive_hud_layout,
        )
            .chain()
            .after(crate::core::LayoutProbeResize),
    );
}

#[test]
fn spells_phone_reader_resize_keeps_source_reference_at_same_ink_offset() {
    for scale in [1., 1.25] {
        resize_reference(scale);
    }
}
fn resize_reference(scale: f32) {
    let mut app = fixture_scaled(true, scale);
    register_resize(&mut app);
    let (root, viewport, group) = log(&mut app);
    for index in 0..3 {
        app.world_mut()
            .resource_mut::<crate::combat::hud::CombatLog>()
            .push(format!("{index}: Șerban și țâșnirea — ffi, e\u{301}. ").repeat(4));
        app.update();
    }
    key(&mut app, KeyCode::Tab);
    key(&mut app, KeyCode::PageUp);
    let (text, frozen) = log_text(&app, root);
    let reference = visible_reference(&app, text, viewport);
    let byte = reference.0;
    assert!(frozen.is_char_boundary(byte));
    for width in [430, 320, 390] {
        let window = window(&mut app);
        app.world_mut()
            .get_mut::<Window>(window)
            .unwrap()
            .resolution
            .set_physical_resolution(
                (width as f32 * scale).round() as u32,
                (844_f32 * scale).round() as u32,
            );
        let actual_width = app.world().get::<Window>(window).unwrap().width();
        let actual_height = app.world().get::<Window>(window).unwrap().height();
        input(
            &mut app,
            bevy::window::WindowResized {
                window,
                width: actual_width,
                height: actual_height,
            },
        );
        for _ in 0..6 {
            app.update();
            assert_eq!(
                app.world().get::<Text>(text).unwrap().0,
                frozen,
                "resize never substitutes words"
            );
        }
        assert_eq!(app.world().resource::<InputFocus>().get(), Some(root));
        assert_eq!(
            app.world().get::<ComputedNode>(viewport).unwrap().size().x,
            app.world().get::<Window>(window).unwrap().physical_width() as f32 - 72. * scale,
            "genuine resized/wrapped viewport"
        );
        let actual = visible_reference(&app, text, viewport).0;
        eprintln!(
            "READER_CHARACTER_ANCHOR width={width} expected_byte={byte} actual_byte={actual} scroll={} clip={:?}",
            position(&app, viewport),
            rect(&app, viewport)
        );
        // Approved clarification: the old SOURCE cluster is the reference;
        // an earlier newly wrapped row prefix is not hidden or substituted.
        let restored = crate::combat::hud::log_glyph_anchor(
            app.world().get::<ComputedNode>(text).unwrap(),
            app.world().get::<UiGlobalTransform>(text).unwrap(),
            app.world().get::<bevy::text::TextLayoutInfo>(text).unwrap(),
            app.world()
                .get::<bevy::text::ComputedTextBlock>(text)
                .unwrap(),
            physical_view(&app, viewport),
            Some((byte, reference.1, reference.2)),
        )
        .unwrap();
        assert_eq!(
            restored, reference,
            "same source byte/span/glyph and EXACT relative ink offset, no tolerance"
        );
        let stable = position(&app, viewport);
        app.update();
        assert_eq!(
            position(&app, viewport),
            stable,
            "resolved layout remains stable without another input"
        );
        assert_eq!(
            app.world().get::<ScrollPosition>(group).unwrap().0,
            Vec2::ZERO
        );
    }
}

fn bottom(app: &App, viewport: Entity) -> f32 {
    let node = app.world().get::<ComputedNode>(viewport).unwrap();
    ((node.content_size().y - node.size().y) * node.inverse_scale_factor()).max(0.)
}

#[test]
fn spells_phone_reader_real_keys_keep_one_measured_line_overlap() {
    let mut app = fixture(true);
    let (root, viewport, group) = log(&mut app);
    let original = rect(&app, root);
    key(&mut app, KeyCode::Tab);
    assert_eq!(app.world().resource::<InputFocus>().get(), Some(root));
    let (text, source) = log_text(&app, root);
    let node = app.world().get::<ComputedNode>(viewport).unwrap();
    let line = app
        .world()
        .get::<bevy::text::ComputedTextBlock>(text)
        .unwrap()
        .buffer()
        .lines()
        .map(|line| line.metrics().line_height * node.inverse_scale_factor())
        .reduce(f32::max)
        .unwrap();
    let page = node.size().y * node.inverse_scale_factor() - line;
    assert!(page > 0.);
    let initial = position(&app, viewport);
    key(&mut app, KeyCode::PageUp);
    assert_eq!(position(&app, viewport), (initial - page).max(0.));
    key(&mut app, KeyCode::Home);
    assert_eq!(position(&app, viewport), 0.);
    key(&mut app, KeyCode::PageDown);
    assert_eq!(position(&app, viewport), page.min(initial));
    key(&mut app, KeyCode::End);
    assert_eq!(position(&app, viewport), bottom(&app, viewport));
    key(&mut app, KeyCode::Enter);
    key(&mut app, KeyCode::Space);
    assert_eq!(app.world().get::<Text>(text).unwrap().0, source);
    assert_inert(&app, root, group, original);
    key(&mut app, KeyCode::Tab);
    assert_ne!(
        app.world().resource::<InputFocus>().get(),
        Some(root),
        "read-only region never traps Tab"
    );
}

#[test]
fn spells_phone_reader_freezes_exact_current_three_through_eviction_end_and_blur() {
    let mut app = fixture(true);
    let (root, viewport, _) = log(&mut app);
    key(&mut app, KeyCode::Tab);
    let (text, frozen) = log_text(&app, root);
    wheel(&mut app, Vec2::new(195., 180.), 24., MouseScrollUnit::Pixel);
    assert!(position(&app, viewport) < bottom(&app, viewport));
    for index in 0..11 {
        app.world_mut()
            .resource_mut::<crate::combat::hud::CombatLog>()
            .push(format!(
                "{index}: Șțâăî — ffi e\u{301}\nContinuare românească."
            ));
        app.update();
        assert_eq!(
            app.world().get::<Text>(text).unwrap().0,
            frozen,
            "eviction cannot replace frozen words"
        );
    }
    assert_eq!(
        app.world()
            .resource::<crate::combat::hud::CombatLog>()
            .lines()
            .count(),
        8
    );
    let live = app
        .world()
        .resource::<crate::combat::hud::CombatLog>()
        .to_text_capped(3);
    key(&mut app, KeyCode::End);
    assert_eq!(app.world().get::<Text>(text).unwrap().0, live);
    assert_eq!(position(&app, viewport), bottom(&app, viewport));
    key(&mut app, KeyCode::PageUp);
    let (_, frozen) = log_text(&app, root);
    app.world_mut()
        .resource_mut::<crate::combat::hud::CombatLog>()
        .push("Mesajul nou de după lectură.");
    app.update();
    assert_eq!(app.world().get::<Text>(text).unwrap().0, frozen);
    key(&mut app, KeyCode::Tab);
    assert_ne!(app.world().resource::<InputFocus>().get(), Some(root));
    assert_eq!(
        app.world().get::<Text>(text).unwrap().0,
        app.world()
            .resource::<crate::combat::hud::CombatLog>()
            .to_text_capped(3)
    );
    assert_eq!(position(&app, viewport), bottom(&app, viewport));
}
