use super::*;

fn resize(app: &mut App, width: u32, height: u32, scale: f32) {
    let window = window(app);
    app.world_mut()
        .get_mut::<Window>(window)
        .unwrap()
        .resolution
        .set_physical_resolution(
            (width as f32 * scale).round() as u32,
            (height as f32 * scale).round() as u32,
        );
    let size = app.world().get::<Window>(window).unwrap().resolution.size();
    input(
        app,
        bevy::window::WindowResized {
            window,
            width: size.x,
            height: size.y,
        },
    );
    for _ in 0..10 {
        app.update();
    }
}
fn lookup(
    app: &App,
    text: Entity,
    viewport: Entity,
    reference: (usize, usize, usize, f32),
) -> (usize, usize, usize, f32) {
    crate::combat::hud::log_glyph_anchor(
        app.world().get::<ComputedNode>(text).unwrap(),
        app.world().get::<UiGlobalTransform>(text).unwrap(),
        app.world().get::<bevy::text::TextLayoutInfo>(text).unwrap(),
        app.world()
            .get::<bevy::text::ComputedTextBlock>(text)
            .unwrap(),
        physical_view(app, viewport),
        Some((reference.0, reference.1, reference.2)),
    )
    .unwrap()
}

#[test]
fn spells_phone_reader_resize_genuine_physical_top_bottom_clamps_and_reference_recovery() {
    for scale in [1., 1.25] {
        for kind in ["top", "bottom"] {
            let mut app = fixture_scaled(true, scale);
            register_resize(&mut app);
            let (root, viewport, group) = log(&mut app);
            for index in 0..3 {
                app.world_mut()
                    .resource_mut::<crate::combat::hud::CombatLog>()
                    // Repeated SAME glyph makes occurrence-by-source-byte
                    // identity necessary; no descender closes the inter-line
                    // ink gap needed for a genuine positive-offset TOP clamp.
                    .push(if kind == "top" {
                        "A ".repeat(80)
                    } else {
                        format!("{index}: Șerban și țâșnirea — ffi, e\u{301}. ").repeat(4)
                    });
                app.update();
            }
            key(&mut app, KeyCode::Tab);
            if kind == "bottom" {
                key(&mut app, KeyCode::PageUp);
            } else {
                key(&mut app, KeyCode::Home);
                let (text, _) = log_text(&app, root);
                let layout = app.world().get::<bevy::text::TextLayoutInfo>(text).unwrap();
                let bottom = layout
                    .glyphs
                    .iter()
                    .filter(|glyph| glyph.line_index == 0)
                    .map(|glyph| glyph.position.y + glyph.atlas_info.rect.height() / 2.)
                    .reduce(f32::max)
                    .unwrap();
                let unit = app
                    .world()
                    .get::<ComputedNode>(viewport)
                    .unwrap()
                    .inverse_scale_factor();
                let point = Vec2::new(rect(&app, root).center().x, rect(&app, root).min.y + 8.);
                wheel(&mut app, point, -bottom * unit, MouseScrollUnit::Pixel);
            }
            let (text, frozen) = log_text(&app, root);
            let reference = visible_reference(&app, text, viewport);
            assert!(frozen.is_char_boundary(reference.0));
            resize(&mut app, if kind == "top" { 690 } else { 390 }, 1400, scale);
            let current = lookup(&app, text, viewport, reference);
            let node = app.world().get::<ComputedNode>(viewport).unwrap();
            let maximum = (node.content_size().y - node.size().y).max(0.).floor();
            let required = node.scroll_position.y + current.3 - reference.3;
            if kind == "top" {
                assert!(
                    required < 0.,
                    "genuine TOP clamp not a made-up unavailable offset"
                );
                assert_eq!(node.scroll_position.y, 0.);
            } else {
                assert!(
                    required > maximum,
                    "genuine BOTTOM clamp not anchor-visible-anywhere"
                );
                assert_eq!(node.scroll_position.y, maximum);
            }
            assert_eq!(
                node.scroll_position.y,
                required.clamp(0., maximum),
                "closest physically available offset, exactly"
            );
            eprintln!(
                "READER_PHYSICAL_CLAMP kind={kind} scale={scale} wanted={required} actual={} maximum={maximum} original={reference:?} now={current:?}",
                node.scroll_position.y
            );
            assert_eq!(app.world().get::<Text>(text).unwrap().0, frozen);
            assert_eq!(app.world().resource::<InputFocus>().get(), Some(root));
            assert_eq!(position(&app, group), 0.);
            resize(&mut app, 390, 844, scale);
            assert_eq!(
                lookup(&app, text, viewport, reference),
                reference,
                "original exact source reference/offset recovered when physically available again"
            );
            assert_eq!(app.world().get::<Text>(text).unwrap().0, frozen);
        }
    }
}
