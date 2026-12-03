//! Real routed wheel/captured touch with unrelated keyboard focus.
use super::*;

#[test]
fn spells_phone_reader_unfocused_pointer_snapshot_survives_eviction_without_focus_steal() {
    for focus_kind in 0..3 {
        for use_touch in [false, true] {
            let mut app = fixture(true);
            let (root, viewport, _) = log(&mut app);
            let initial_focus = match focus_kind {
                0 => None,
                1 => Some(
                    app.world_mut()
                        .query_filtered::<Entity, With<crate::combat::pause::PauseButton>>()
                        .single(app.world())
                        .unwrap(),
                ),
                _ => Some(
                    app.world_mut()
                        .query_filtered::<Entity, With<CategoryButton>>()
                        .iter(app.world())
                        .next()
                        .unwrap(),
                ),
            };
            app.insert_resource(
                initial_focus.map_or_else(InputFocus::default, InputFocus::from_entity),
            );
            app.update();
            let point = physical_view(&app, viewport).center();
            let scroll_up = |app: &mut App| {
                if use_touch {
                    touch(app, 71, TouchPhase::Started, point);
                    // Preserve the existing routed-touch sign contract (the
                    // routing fixture's upward move reads toward older text).
                    touch(app, 71, TouchPhase::Moved, point - Vec2::Y * 24.);
                    touch(app, 71, TouchPhase::Ended, point - Vec2::Y * 24.);
                } else {
                    wheel(app, point, 24., MouseScrollUnit::Pixel);
                }
            };
            scroll_up(&mut app);
            app.update();
            let (text, frozen) = log_text(&app, root);
            let offset = position(&app, viewport);
            let reference = visible_reference(&app, text, viewport);
            assert!(
                offset < bottom(&app, viewport),
                "focus={focus_kind},touch={use_touch},offset={offset},bottom={},point={point:?}",
                bottom(&app, viewport)
            );
            assert_eq!(
                app.world().resource::<InputFocus>().get(),
                initial_focus,
                "pointer never acquires keyboard focus"
            );
            for _ in 0..11 {
                app.world_mut()
                    .resource_mut::<crate::combat::hud::CombatLog>()
                    .push("Duplicat Șț ffi e\u{301} — mesaj nou și continuare. ".repeat(6));
                app.update();
                assert_eq!(
                    app.world().get::<Text>(text).unwrap().0,
                    frozen,
                    "focus={focus_kind},touch={use_touch}: exact displayed3 survive append/eviction"
                );
                assert_eq!(position(&app, viewport), offset, "no bottom jump");
                assert_eq!(
                    visible_reference(&app, text, viewport),
                    reference,
                    "exact source/span/glyph/ink reference"
                );
                assert_eq!(app.world().resource::<InputFocus>().get(), initial_focus);
            }
            assert_eq!(
                app.world()
                    .resource::<crate::combat::hud::CombatLog>()
                    .lines()
                    .count(),
                8
            );
            // Genuine pointer bottom intent resumes latest3 without changing focus.
            wheel(&mut app, point, -10000., MouseScrollUnit::Pixel);
            for _ in 0..3 {
                app.update();
            }
            let live = app
                .world()
                .resource::<crate::combat::hud::CombatLog>()
                .to_text_capped(3);
            assert_eq!(app.world().get::<Text>(text).unwrap().0, live);
            assert_eq!(position(&app, viewport), bottom(&app, viewport));
            assert_eq!(app.world().resource::<InputFocus>().get(), initial_focus);
            scroll_up(&mut app);
            app.update();
            let (_, again) = log_text(&app, root);
            app.world_mut()
                .resource_mut::<crate::combat::hud::CombatLog>()
                .push("Noul mesaj după citirea numai cu pointerul.");
            app.update();
            assert_eq!(app.world().get::<Text>(text).unwrap().0, again);
            // Enter the log with real Tab navigation. Unrelated focus transitions
            // beforehand must not count as blur; only ACTUAL log→other resumes.
            for _ in 0..16 {
                if app.world().resource::<InputFocus>().get() == Some(root) {
                    break;
                }
                key(&mut app, KeyCode::Tab);
                assert_eq!(app.world().get::<Text>(text).unwrap().0, again);
            }
            assert_eq!(app.world().resource::<InputFocus>().get(), Some(root));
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
    }
}
