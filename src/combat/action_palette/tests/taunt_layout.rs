//! Actual bundled-font CPU layout; no raster approval, font shrink or layout fork.
use super::*;
use crate::ui_widgets::focus::{FocusNavigationSet, InputFocus};

pub(super) fn enter(app: &mut App) {
    use bevy::input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    };
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::Enter,
            logical_key: Key::Enter,
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    }
    settle(app);
}
pub(super) fn ink_rects(app: &App, text: Entity) -> Vec<Rect> {
    let node = app.world().get::<ComputedNode>(text).unwrap();
    let at = logical_node_rect(app.world().get::<UiGlobalTransform>(text).unwrap(), node);
    let scale = node.inverse_scale_factor();
    app.world()
        .get::<bevy::text::TextLayoutInfo>(text)
        .unwrap()
        .glyphs
        .iter()
        .map(|glyph| {
            Rect::from_center_size(
                at.min + glyph.position * scale,
                glyph.atlas_info.rect.size() * scale,
            )
        })
        .collect()
}
pub(super) fn assert_text_ink_inside(app: &App, text: Entity, outer: Rect) {
    let node = app.world().get::<ComputedNode>(text).unwrap();
    let at = logical_node_rect(app.world().get::<UiGlobalTransform>(text).unwrap(), node);
    let layout = app.world().get::<bevy::text::TextLayoutInfo>(text).unwrap();
    assert!(
        !layout.glyphs.is_empty(),
        "must use the actual bundled font, not rectangle-only geometry"
    );
    let scale = node.inverse_scale_factor();
    for glyph in &layout.glyphs {
        let ink = Rect::from_center_size(
            at.min + glyph.position * scale,
            glyph.atlas_info.rect.size() * scale,
        );
        assert!(
            contains(outer.inflate(0.5), ink),
            "actual glyph ink {ink:?} leaves tile {outer:?}; text={:?}",
            app.world().get::<Text>(text)
        );
        if let Some(clip) = app.world().get::<CalculatedClip>(text) {
            assert!(
                contains(clip.clip.inflate(0.5), ink),
                "actual ancestor clip loses glyph ink"
            );
        }
    }
}
pub(super) fn text_descendants(app: &App, root: Entity) -> Vec<Entity> {
    let mut result = Vec::new();
    if app.world().get::<Text>(root).is_some() {
        result.push(root);
    }
    if let Some(children) = app.world().get::<Children>(root) {
        for child in children.iter() {
            result.extend(text_descendants(app, child));
        }
    }
    result
}
#[test]
fn taunt_phone_all_five_categories_have_readable_actual_glyphs_and_real_keyboard_special() {
    for (width, grown) in [320, 390, 430]
        .into_iter()
        .flat_map(|w| [false, true].map(|grown| (w, grown)))
    {
        let mut app = cpu_hud_mode(width, 844, true);
        app.init_resource::<PhonePaletteState>();
        if grown {
            let mut owner = app.world_mut().resource_mut::<CombatEffects>();
            owner
                .0
                .apply(
                    crate::combat::effects::TAUNT_HIT_PENALTY,
                    CombatSide::Enemy,
                    CombatSide::Player,
                )
                .unwrap();
            owner
                .0
                .apply(
                    crate::combat::effects::GUARD,
                    CombatSide::Enemy,
                    CombatSide::Enemy,
                )
                .unwrap();
        }
        let owner_before = app.world().resource::<CombatEffects>().0.checkpoint();
        app.add_systems(
            Update,
            (handle_category_buttons, sync_phone_open_category)
                .chain()
                .after(FocusNavigationSet),
        );
        settle(&mut app);
        let categories: Vec<_> = app
            .world_mut()
            .query::<(Entity, &CategoryButton, &ComputedNode, &UiGlobalTransform)>()
            .iter(app.world())
            .map(|(e, b, n, t)| (e, b.category, logical_node_rect(t, n)))
            .collect();
        assert_eq!(categories.len(), 5);
        let mut category_ink = Vec::new();
        for (entity, category, rect) in categories {
            assert_eq!(
                rect.height(),
                56.0,
                "same target height, not merely a minimum"
            );
            assert!(
                rect.width() >= 44.0 && rect.height() >= 44.0,
                "{width}/{category:?}: {rect:?}"
            );
            assert!(contains(
                Rect::from_corners(Vec2::ZERO, Vec2::new(width as f32, 844.)),
                rect
            ));
            for text in text_descendants(&app, entity) {
                assert_eq!(
                    app.world().get::<TextFont>(text).unwrap().font_size,
                    bevy::text::FontSize::Px(16.0),
                    "no shrink"
                );
                let label = app.world().get::<Text>(text).unwrap();
                assert_eq!(
                    label.0,
                    category_label(category),
                    "complete unchanged accessible label"
                );
                let layout = app.world().get::<bevy::text::TextLayoutInfo>(text).unwrap();
                assert_eq!(
                    layout.glyphs.len(),
                    label.chars().count(),
                    "every category character rendered (no ligatures in these labels)"
                );
                let lines: std::collections::BTreeSet<_> =
                    layout.glyphs.iter().map(|g| g.line_index).collect();
                let ink = ink_rects(&app, text);
                let min_y = ink.iter().map(|r| r.min.y).fold(f32::INFINITY, f32::min);
                let max_y = ink
                    .iter()
                    .map(|r| r.max.y)
                    .fold(f32::NEG_INFINITY, f32::max);
                let text_rect = logical_node_rect(
                    app.world().get::<UiGlobalTransform>(text).unwrap(),
                    app.world().get::<ComputedNode>(text).unwrap(),
                );
                eprintln!(
                    "TAUNT_CATEGORY_RAW width={width} grown={grown} category={category:?} label={} target={rect:?} text_node={text_rect:?} layout_size={:?} lines={lines:?} clip={:?} ALL_ink={ink:?}",
                    label.0,
                    layout.size,
                    app.world().get::<CalculatedClip>(text)
                );
                eprintln!(
                    "TAUNT_CATEGORY_INK width={width} grown={grown} label={} characters={} glyphs={} lines={} actual_ink_height={} target_height={}",
                    label.0,
                    label.chars().count(),
                    ink.len(),
                    lines.len(),
                    max_y - min_y,
                    rect.height()
                );
                assert!(
                    !lines.is_empty() && lines.len() <= 2,
                    "must actually fit in at most two lines: {lines:?}; label={}; target={rect:?}; text_node={text_rect:?}; ink={ink:?}",
                    label.0
                );
                assert_text_ink_inside(&app, text, rect);
                assert!(
                    max_y - min_y <= rect.height(),
                    "actual descender/bearing ink must fit height"
                );
                category_ink.push((category, ink));
            }
            eprintln!(
                "TAUNT_PHONE_CATEGORY width={width} grown={grown} category={category:?} actual_font16=true rect={rect:?} all_ink_visible=true"
            );
        }
        for (index, (category, ink)) in category_ink.iter().enumerate() {
            for (other, other_ink) in category_ink.iter().skip(index + 1) {
                for a in ink {
                    for b in other_ink {
                        assert!(
                            !(a.min.x < b.max.x
                                && a.max.x > b.min.x
                                && a.min.y < b.max.y
                                && a.max.y > b.min.y),
                            "adjacent category ink overlaps: {category:?}/{other:?} {a:?}/{b:?}"
                        );
                    }
                }
            }
        }
        tab(&mut app); // real pause target
        // The complete vocabulary now includes Spells; this protected
        // untrained actor must still have exactly the original five targets.
        for expected in [
            ActionCategory::Strikes,
            ActionCategory::Defense,
            ActionCategory::Movement,
            ActionCategory::Utility,
            ActionCategory::Special,
        ] {
            tab(&mut app);
            let focused = app.world().resource::<InputFocus>().get().unwrap();
            assert_eq!(
                app.world().get::<CategoryButton>(focused).unwrap().category,
                expected,
                "real keyboard category tab order"
            );
            assert_eq!(
                app.world().get::<Outline>(focused).unwrap().color,
                GOLD,
                "visible focus ring"
            );
        }
        let focused = app.world().resource::<InputFocus>().get().unwrap();
        assert_eq!(
            app.world().get::<CategoryButton>(focused).unwrap().category,
            ActionCategory::Special
        );
        enter(&mut app);
        assert_eq!(
            app.world().resource::<PhonePaletteState>().open,
            Some(ActionCategory::Special)
        );
        let actions: Vec<_> = app
            .world_mut()
            .query::<(Entity, &ActionButton)>()
            .iter(app.world())
            .map(|(e, b)| (e, b.id))
            .collect();
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0].1, "batjocura");
        assert_eq!(
            app.world_mut()
                .query::<&CategoryButton>()
                .iter(app.world())
                .count()
                + actions.len(),
            6,
            "all five category targets plus the sole open Special action"
        );
        let button = actions[0].0;
        let rect = logical_node_rect(
            app.world().get::<UiGlobalTransform>(button).unwrap(),
            app.world().get::<ComputedNode>(button).unwrap(),
        );
        assert!(rect.width() >= 44.0 && rect.height() >= 44.0);
        let targets:Vec<_>=app.world_mut().query_filtered::<(Entity,&ComputedNode,&UiGlobalTransform),Or<(With<CategoryButton>,With<ActionButton>)>>().iter(app.world()).map(|(entity,node,at)|(entity,logical_node_rect(at,node))).collect();
        assert_eq!(targets.len(), 6);
        let window = Rect::from_corners(Vec2::ZERO, Vec2::new(width as f32, 844.));
        for (index, (entity, target)) in targets.iter().enumerate() {
            assert!(target.width() >= 44.0 && target.height() >= 44.0);
            assert!(contains(window, *target));
            if let Some(clip) = app.world().get::<CalculatedClip>(*entity) {
                assert!(contains(clip.clip, *target));
            }
            for text in text_descendants(&app, *entity) {
                assert_text_ink_inside(&app, text, *target);
            }
            for (_, other) in targets.iter().skip(index + 1) {
                assert!(
                    !(target.min.x < other.max.x
                        && target.max.x > other.min.x
                        && target.min.y < other.max.y
                        && target.max.y > other.min.y),
                    "six real targets cannot overlap"
                );
            }
        }
        assert!(
            text_descendants(&app, button).iter().any(|entity| app
                .world()
                .get::<Text>(*entity)
                .is_some_and(|text| text.0 == "Batjocură")),
            "unchanged action accessible name"
        );
        for text in text_descendants(&app, button) {
            assert_text_ink_inside(&app, text, rect);
        }
        tab(&mut app); // wraps to pause
        tab(&mut app); // sole open Special action
        assert_eq!(app.world().resource::<InputFocus>().get(), Some(button));
        let clip = app.world().get::<CalculatedClip>(button);
        if let Some(clip) = clip {
            assert!(contains(clip.clip, rect));
        }
        assert_eq!(
            app.world().resource::<CombatEffects>().0.checkpoint(),
            owner_before,
            "view/focus cannot tick canonical owner"
        );
        if grown {
            let texts: Vec<_> = app
                .world_mut()
                .query::<(Entity, &crate::combat::effect_ui::EffectSummaryText, &Text)>()
                .iter(app.world())
                .filter(|(_, meta, _)| {
                    meta.row.placement == crate::combat::effect_ui::SummaryPlacement::Phone
                        && meta.row.side == CombatSide::Player
                })
                .map(|(e, meta, text)| (e, meta.shape, text.0.clone()))
                .collect();
            assert_eq!(texts.len(), 2);
            for (entity, shape, text) in texts {
                assert_eq!(
                    text,
                    if shape {
                        "-"
                    } else {
                        "Batjocorit · 1 acțiune"
                    }
                );
                assert_text_ink_inside(
                    &app,
                    entity,
                    Rect::from_corners(Vec2::ZERO, Vec2::new(width as f32, 844.)),
                );
            }
        }
        eprintln!(
            "TAUNT_PHONE_SPECIAL width={width} grown={grown} rect={rect:?} real_keyboard_open_and_focus=true all_ink_visible=true min44=true"
        );
    }
}

#[test]
fn taunt_same_focused_tenth_action_recovers_zero_and_positive_undersized_viewports() {
    let mut app = cpu_hud(1067, 800);
    app.init_resource::<PhonePaletteState>();
    app.add_systems(
        Update,
        (
            crate::combat::hud::apply_letterbox_to_hud_root,
            rebuild_action_bar_on_breakpoint_change,
        ),
    );
    settle(&mut app);
    for _ in 0..11 {
        tab(&mut app);
    }
    let focused = app.world().resource::<InputFocus>().get().unwrap();
    assert_eq!(
        app.world().get::<ActionButton>(focused).unwrap().id,
        "batjocura"
    );
    let entities: Vec<_> = app
        .world_mut()
        .query_filtered::<Entity, With<ActionButton>>()
        .iter(app.world())
        .collect();
    assert_eq!(entities.len(), 10);
    for (tiny, supported) in [(16., 800.), (0.5, 600.), (0., 800.), (400., 600.)] {
        recovery::resize_desktop(&mut app, tiny);
        let inner = app
            .world_mut()
            .query_filtered::<&ComputedNode, With<desktop_fit::DesktopBannerViewport>>()
            .single(app.world())
            .unwrap()
            .size()
            .y;
        assert!(
            inner < 44.0,
            "do not fabricate usability below a full target"
        );
        assert_eq!(app.world().resource::<InputFocus>().get(), Some(focused));
        recovery::resize_desktop(&mut app, supported);
        assert_eq!(app.world().resource::<InputFocus>().get(), Some(focused));
        let current: Vec<_> = app
            .world_mut()
            .query_filtered::<Entity, With<ActionButton>>()
            .iter(app.world())
            .collect();
        assert_eq!(current, entities, "same entities, no respawn/recovery shim");
        let rect = logical_node_rect(
            app.world().get::<UiGlobalTransform>(focused).unwrap(),
            app.world().get::<ComputedNode>(focused).unwrap(),
        );
        assert!(rect.width() >= 44.0 && rect.height() >= 44.0);
        assert!(contains(
            app.world().get::<CalculatedClip>(focused).unwrap().clip,
            rect
        ));
        eprintln!(
            "TAUNT_TENTH_RECOVERY tiny={tiny} supported={supported} same_entity={focused:?} true_clip={rect:?} min44=true"
        );
    }
}
