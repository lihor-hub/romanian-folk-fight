//! #181 new Cast caption only: actual production factory/font/atlas ink,
//! populated mana/status/log and loaded production cutouts. Not browser pixels.
use super::*;

fn obstacles(app: &mut App) -> Vec<(String, Rect)> {
    let mut result = Vec::new();
    let panels: Vec<_> = app
        .world_mut()
        .query::<(Entity, &FighterPanelRoot)>()
        .iter(app.world())
        .map(|(e, p)| (e, p.0))
        .collect();
    for (entity, side) in panels {
        result.push((format!("status-{side:?}"), rect(app, entity)));
    }
    for (name, entity) in [
        (
            "palette",
            app.world_mut()
                .query_filtered::<Entity, With<ActionBarRoot>>()
                .single(app.world())
                .unwrap(),
        ),
        (
            "log",
            app.world_mut()
                .query_filtered::<Entity, With<LogPanelRoot>>()
                .single(app.world())
                .unwrap(),
        ),
        (
            "pause",
            app.world_mut()
                .query_filtered::<Entity, With<crate::combat::pause::PauseButton>>()
                .single(app.world())
                .unwrap(),
        ),
    ] {
        result.push((name.into(), rect(app, entity)));
    }
    let letterbox = *app.world().resource::<LetterboxRect>();
    let sprites: Vec<_> = app
        .world_mut()
        .query::<(
            Entity,
            &Sprite,
            Option<&bevy::camera::primitives::Aabb>,
            &GlobalTransform,
        )>()
        .iter(app.world())
        .map(|(e, _, b, t)| (e, b.copied(), *t))
        .collect();
    let mut parts = 0;
    for (entity, bounds, transform) in sprites {
        let mut ancestor = entity;
        let side = loop {
            if app.world().get::<PlayerFighter>(ancestor).is_some() {
                break Some("player");
            }
            if app.world().get::<EnemyFighter>(ancestor).is_some() {
                break Some("enemy");
            }
            let Some(parent) = app.world().get::<ChildOf>(ancestor) else {
                break None;
            };
            ancestor = parent.parent();
        };
        let Some(side) = side else {
            continue;
        };
        let bounds = bounds.expect("real loaded cutout bounds");
        let mut min = Vec2::splat(f32::INFINITY);
        let mut max = Vec2::splat(f32::NEG_INFINITY);
        for x in [-1., 1.] {
            for y in [-1., 1.] {
                let corner = bounds.center + bounds.half_extents * Vec3A::new(x, y, 0.);
                let point = crate::core::screen_point_for_world_point(
                    transform.transform_point(corner.into()).truncate(),
                    letterbox,
                );
                min = min.min(point);
                max = max.max(point);
            }
        }
        result.push((
            format!("actual-cutout-{side}-{entity}"),
            Rect::from_corners(min, max),
        ));
        parts += 1;
    }
    assert!(
        parts > 20,
        "both actual rigs + authored gear, no proxy bounds"
    );
    result
}

#[test]
fn spells_cast_caption_actual_ink_clears_status_log_and_cutouts() {
    let mut failures = Vec::new();
    let mut cases = 0;
    // Native/fractional physical targets, including the actual failed1280x800
    // desktop and all three existing supported growth-phone widths.
    for (width, height) in [(1280, 800), (320, 844), (390, 844), (430, 844)] {
        for scale in [1., 1.25] {
            let mut app =
                fresh_phone_probe_for_size(UVec2::new(width, height), true, true, true, scale);
            crate::core::register_layout_probe_resize(&mut app);
            app.add_systems(
                Update,
                (
                    crate::combat::hud::apply_letterbox_to_hud_root,
                    crate::combat::hud::apply_responsive_hud_layout,
                )
                    .chain()
                    .after(crate::core::LayoutProbeResize),
            );
            app.add_systems(
                Update,
                rebuild_action_bar_on_breakpoint_change
                    .after(update_action_buttons)
                    .before(sync_phone_open_category),
            );
            let window = app
                .world_mut()
                .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
                .single(app.world())
                .unwrap();
            // Actual resize INPUT drives the production metadata pipeline;
            // merely registering its reader does not emit a resize event.
            app.world_mut().write_message(bevy::window::WindowResized {
                window,
                width: width as f32,
                height: height as f32,
            });
            app.world_mut()
                .run_system_once(stage_probe_rendered_fighters)
                .unwrap();
            let pool = crate::announcer::lines::pool(crate::announcer::LineKey::Cast);
            assert_eq!(pool.len(), 5);
            for index in 0..pool.len() {
                for damage in [1, 16, i32::MAX] {
                    let banner = crate::announcer::stage_banner_for_layout_probe(
                        app.world_mut(),
                        crate::announcer::LineKey::Cast,
                        index,
                        "Ucenicul Solomonar",
                        "Hoț de codru",
                        damage,
                    );
                    for _ in 0..17 {
                        app.update();
                    }
                    let font = app.world().get::<TextFont>(banner.1).unwrap();
                    assert_eq!(font.font_size, bevy::text::FontSize::Px(22.));
                    assert_eq!(
                        font.font,
                        app.world().resource::<UiFont>().font.clone().into()
                    );
                    let source = app.world().get::<Text>(banner.1).unwrap().0.clone();
                    assert!(source.contains(&damage.to_string()));
                    let ink: Vec<_> = ink_rects(&app, banner.1)
                        .into_iter()
                        .filter(|r| r.size().min_element() > 0.)
                        .collect();
                    assert!(!ink.is_empty());
                    let union = ink.iter().skip(1).fold(ink[0], |a, b| {
                        Rect::from_corners(a.min.min(b.min), a.max.max(b.max))
                    });
                    let panel = rect(&app, banner.0);
                    let window =
                        Rect::from_corners(Vec2::ZERO, Vec2::new(width as f32, height as f32));
                    if !contains(window, panel) {
                        failures.push(format!(
                            "{width}/{scale}/{index}/{damage} panel outside window: {panel:?}"
                        ));
                    }
                    for glyph in &ink {
                        if !contains(panel, *glyph) || !contains(window, *glyph) {
                            failures.push(format!(
                                "{width}/{scale}/{index}/{damage} clipped real glyph{glyph:?}"
                            ));
                        }
                    }
                    let obs = obstacles(&mut app);
                    for (name, obstacle) in &obs {
                        if !panel.intersect(*obstacle).is_empty()
                            || ink.iter().any(|g| !g.intersect(*obstacle).is_empty())
                        {
                            failures.push(format!("{width}/{scale}/{index}/{damage} NEW Cast caption collides {name}: panel={panel:?} ink={union:?} obstacle={obstacle:?} text={source}"));
                        }
                    }
                    let mana: Vec<_> = app
                        .world_mut()
                        .query::<(&Text, &HudLabel)>()
                        .iter(app.world())
                        .filter(|(_, l)| {
                            matches!(
                                l,
                                HudLabel::Pool {
                                    pool: Pool::Mana,
                                    ..
                                }
                            )
                        })
                        .map(|(t, _)| t.0.clone())
                        .collect();
                    assert_eq!(mana.len(), 2, "both populated caster status labels");
                    eprintln!(
                        "CAST_CAPTION_REAL_INK width={width} height={height} scale={scale} entry={index} damage={damage} glyphs={} panel={panel:?} ink={union:?} mana={mana:?} status={:?} text={source}",
                        ink.len(),
                        obs.iter()
                            .filter(|(n, _)| n.starts_with("status"))
                            .collect::<Vec<_>>()
                    );
                    cases += 1;
                    let root = app.world().get::<ChildOf>(banner.0).unwrap().parent();
                    app.world_mut().entity_mut(root).despawn();
                }
            }
        }
    }
    eprintln!(
        "CAST_CAPTION_PROFILES cases={cases} failures={}",
        failures.len()
    );
    assert!(
        failures.is_empty(),
        "STOP new caption ink/background collides; do NOT alter fonts/HUD/clip/tolerance: {failures:#?}"
    );
}
