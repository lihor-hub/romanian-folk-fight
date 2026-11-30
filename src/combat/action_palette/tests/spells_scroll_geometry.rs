//! Bounded viewport geometry, separate from character reach/snapshot proofs.
use super::*;

#[test]
fn spells_phone_bounded_physical_snap_all_twelve_at_native_and_fractional_scale() {
    let mut violations = Vec::new();
    let mut cases = 0;
    for scale in [1., 1.25] {
        for width in [320, 390, 430] {
            for effects in [false, true] {
                let mut measured_line = None;
                for populated in [true, false] {
                    let mut app = fresh_phone_probe_scaled(width, effects, populated, true, scale);
                    let root = app
                        .world_mut()
                        .query_filtered::<Entity, With<LogPanelRoot>>()
                        .single(app.world())
                        .unwrap();
                    let original_text = text_descendants(&app, root);
                    assert_eq!(original_text.len(), 1);
                    app.world_mut()
                        .run_system_once(stage_probe_rendered_fighters)
                        .unwrap();
                    let banner = crate::announcer::stage_banner_for_layout_probe(
                        app.world_mut(),
                        crate::announcer::LineKey::FightStart,
                        0,
                        "Ucenicul Solomonar",
                        "Solomonar",
                        0,
                    );
                    for _ in 0..17 {
                        app.update();
                    }
                    super::pointer::key(&mut app, KeyCode::Tab);
                    assert_eq!(app.world().resource::<InputFocus>().get(), Some(root));
                    assert_eq!(
                        text_descendants(&app, root),
                        original_text,
                        "same original Text entity"
                    );
                    let geometry = readable_phone_geometry(&mut app, banner);
                    let Some(state) = app.world().get::<crate::combat::hud::BoundedPhoneLog>(root)
                    else {
                        violations.push(format!("unsupported bounded geometry width={width} scale={scale} effects={effects} populated={populated}"));
                        continue;
                    };
                    let inner = state.viewport;
                    let group = state.focus_group;
                    let hud = app.world().get::<ChildOf>(group).unwrap().parent();
                    assert_eq!(
                        app.world().get::<ScrollPosition>(group).unwrap().0,
                        Vec2::ZERO
                    );
                    assert_eq!(
                        app.world().get::<ScrollPosition>(hud).unwrap().0,
                        Vec2::ZERO
                    );
                    assert_eq!(rect(&app, group), rect(&app, hud));
                    assert_eq!(
                        app.world().get::<Node>(root).unwrap().padding,
                        UiRect::all(Val::Px(crate::theme::PANEL_BORDER_INSET))
                    );
                    assert_eq!(
                        app.world()
                            .get::<TextFont>(original_text[0])
                            .unwrap()
                            .font_size,
                        bevy::text::FontSize::Px(15.)
                    );
                    let computed = app.world().get::<ComputedNode>(root).unwrap();
                    let unit = computed.inverse_scale_factor();
                    assert!(
                        (unit.recip() - scale).abs() < 0.000001,
                        "actual propagated target scale"
                    );
                    let physical = Rect::from_center_size(
                        app.world()
                            .get::<UiGlobalTransform>(root)
                            .unwrap()
                            .translation,
                        computed.size(),
                    );
                    for edge in [physical.min.y, physical.max.y] {
                        assert_eq!(edge, edge.round(), "actual root edge physically aligned");
                    }
                    let clip = app
                        .world()
                        .get::<CalculatedClip>(original_text[0])
                        .expect("true engine clip")
                        .clip;
                    let inner_node = app.world().get::<ComputedNode>(inner).unwrap();
                    let inner_physical = Rect::from_center_size(
                        app.world()
                            .get::<UiGlobalTransform>(inner)
                            .unwrap()
                            .translation,
                        inner_node.size(),
                    );
                    assert_eq!(clip.min.y, inner_physical.min.y);
                    assert_eq!(clip.max.y, inner_physical.max.y);
                    let line_heights: Vec<_> = app
                        .world()
                        .get::<bevy::text::ComputedTextBlock>(original_text[0])
                        .unwrap()
                        .buffer()
                        .lines()
                        .map(|line| line.metrics().line_height * unit)
                        .collect();
                    if populated {
                        assert!(
                            !app.world()
                                .get::<bevy::text::TextLayoutInfo>(original_text[0])
                                .unwrap()
                                .glyphs
                                .is_empty()
                        );
                        let actual = line_heights.iter().copied().reduce(f32::max).unwrap();
                        assert!(actual > 0. && actual.is_finite());
                        measured_line = Some(actual);
                    }
                    // Empty projection shares the exact same font/line-height style;
                    // use the real populated sibling's measured advance, not a nominal
                    // 15*1.2 substitute or dummy words in the live empty Text.
                    let line = measured_line.unwrap();
                    let body = rect(&app, inner).height();
                    if body <= line {
                        violations.push(format!("no whole line plus positive page overlap: {width}/{scale}/{effects}/{populated}: body={body} line={line}"));
                    }
                    let outline = geometry
                        .log
                        .inflate(crate::ui_widgets::focus::FOCUS_RING_OUTSET);
                    if outline.min.x < 0.
                        || outline.min.y < 0.
                        || outline.max.x > width as f32
                        || outline.max.y > 844.
                    {
                        violations.push(format!("outline outside window: {width}/{scale}/{effects}/{populated}: {outline:?}"));
                    }
                    for (name, obstacle) in &geometry.obstacles {
                        let guarded = obstacle.inflate(8.);
                        let intersection = outline.intersect(guarded);
                        if intersection.width() > 0. && intersection.height() > 0. {
                            violations.push(format!("actual safe-outline clearance below8: {width}/{scale}/{effects}/{populated}: {name} outline={outline:?} obstacle={obstacle:?}"));
                        }
                    }
                    eprintln!(
                        "BOUNDED_PHYSICAL_SNAP {}",
                        serde_json::json!({
                            "width":width,"scale":scale,"effects":effects,"populated":populated,
                            "root":[geometry.log.min.x,geometry.log.min.y,geometry.log.max.x,geometry.log.max.y],
                            "physical_edges":[physical.min.y,physical.max.y],"body":body,"line":line,
                            "page_overlap_available":body-line,"obstacles":geometry.obstacles.len()
                        })
                    );
                    cases += 1;
                }
            }
        }
    }
    assert_eq!(cases, 24);
    assert!(
        violations.is_empty(),
        "STOP bounded geometry: {violations:#?}"
    );
}
