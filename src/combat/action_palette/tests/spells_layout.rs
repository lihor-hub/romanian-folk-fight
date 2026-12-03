//! #181: the real builders, bundled font, and ordinary keyboard navigation.
//! These are CPU glyph proofs, not PNG acceptance or an alternate layout.
#[path = "spells_cast_caption.rs"]
mod cast_caption;
#[path = "spells_pointer.rs"]
mod pointer;
#[path = "spells_scroll_geometry.rs"]
mod scroll_geometry;
use super::taunt::{assert_text_ink_inside, enter, ink_rects, text_descendants};
use super::*;
use crate::combat::hud::{HudLabel, Pool, PoolRow};
use crate::creation::HeroPreset;
use crate::spells::{Mana, SpellId};
use crate::ui_widgets::focus::{FocusNavigationSet, InputFocus};

fn caster_phone(width: u32) -> App {
    let mut app = cpu_hud_hero(width, 844, true, HeroPreset::UceniculSolomonar);
    app.init_resource::<PhonePaletteState>();
    app.add_systems(
        Update,
        (
            handle_category_buttons,
            sync_phone_open_category,
            update_category_button_backgrounds,
        )
            .chain()
            .after(FocusNavigationSet),
    );
    settle(&mut app);
    app
}

fn rect(app: &App, entity: Entity) -> Rect {
    logical_node_rect(
        app.world().get::<UiGlobalTransform>(entity).unwrap(),
        app.world().get::<ComputedNode>(entity).unwrap(),
    )
}

#[test]
fn spells_phone_all_six_categories_and_cast_have_real_glyphs_and_keyboard_focus() {
    for (width, grown) in [320, 390, 430]
        .into_iter()
        .flat_map(|width| [false, true].map(|grown| (width, grown)))
    {
        let mut app = caster_phone(width);
        if grown {
            let mut effects = app.world_mut().resource_mut::<CombatEffects>();
            effects
                .0
                .apply(
                    crate::combat::effects::TAUNT_HIT_PENALTY,
                    CombatSide::Enemy,
                    CombatSide::Player,
                )
                .unwrap();
            effects
                .0
                .apply(
                    crate::combat::effects::GUARD,
                    CombatSide::Enemy,
                    CombatSide::Enemy,
                )
                .unwrap();
        }
        settle(&mut app);
        let owner = app.world().resource::<CombatEffects>().0.checkpoint();
        let categories: Vec<_> = app
            .world_mut()
            .query::<(Entity, &CategoryButton)>()
            .iter(app.world())
            .map(|(entity, button)| (entity, button.category))
            .collect();
        assert_eq!(categories.len(), 6);
        let window = Rect::from_corners(Vec2::ZERO, Vec2::new(width as f32, 844.));
        let mut all_ink = Vec::new();
        for (entity, category) in categories {
            let target = rect(&app, entity);
            assert!(
                target.width() >= 48. && target.height() == 56.,
                "{width}/{category:?}: {target:?}"
            );
            assert!(contains(window, target));
            for text in text_descendants(&app, entity) {
                let label = app.world().get::<Text>(text).unwrap();
                assert_eq!(label.0, category_label(category));
                assert_eq!(
                    app.world().get::<TextFont>(text).unwrap().font_size,
                    bevy::text::FontSize::Px(16.)
                );
                let layout = app.world().get::<bevy::text::TextLayoutInfo>(text).unwrap();
                assert_eq!(layout.glyphs.len(), label.chars().count());
                let lines: std::collections::BTreeSet<_> =
                    layout.glyphs.iter().map(|g| g.line_index).collect();
                assert!(!lines.is_empty() && lines.len() <= 2);
                assert_text_ink_inside(&app, text, target);
                all_ink.push((category, ink_rects(&app, text)));
                eprintln!(
                    "SPELLS_CATEGORY width={width} grown={grown} category={category:?} label={} font16 target={target:?} glyphs={} lines={lines:?}",
                    label.0,
                    layout.glyphs.len()
                );
            }
        }
        for (index, (category, ink)) in all_ink.iter().enumerate() {
            for (other, other_ink) in all_ink.iter().skip(index + 1) {
                for a in ink {
                    for b in other_ink {
                        assert!(
                            a.intersect(*b).is_empty(),
                            "neighbor ink overlaps {category:?}/{other:?}: {a:?}/{b:?}"
                        );
                    }
                }
            }
        }
        tab(&mut app); // approved growth reader precedes the legacy controls
        assert!(
            app.world()
                .get::<crate::combat::hud::BoundedPhoneLog>(
                    app.world().resource::<InputFocus>().get().unwrap()
                )
                .is_some()
        );
        tab(&mut app); // pause
        for expected in crate::combat::actions::CATEGORY_ORDER {
            tab(&mut app);
            let focused = app.world().resource::<InputFocus>().get().unwrap();
            assert_eq!(
                app.world().get::<CategoryButton>(focused).unwrap().category,
                expected
            );
            assert_eq!(app.world().get::<Outline>(focused).unwrap().color, GOLD);
        }
        enter(&mut app);
        assert_eq!(
            app.world().resource::<PhonePaletteState>().open,
            Some(ActionCategory::Spells)
        );
        let buttons: Vec<_> = app
            .world_mut()
            .query::<(Entity, &ActionButton)>()
            .iter(app.world())
            .map(|(entity, button)| (entity, *button))
            .collect();
        assert_eq!(buttons.len(), 1);
        let (button, descriptor) = buttons[0];
        assert_eq!(descriptor.id, "cast-descantec-de-foc");
        assert_eq!(
            descriptor.intent,
            CombatAction::Cast(SpellId::DescantecDeFoc)
        );
        let target = rect(&app, button);
        assert!(target.width() >= 44. && target.height() >= 44.);
        assert!(contains(window, target));
        let mut saw_label = false;
        let mut saw_cost = false;
        for text in text_descendants(&app, button) {
            let label = app.world().get::<Text>(text).unwrap();
            let font = app.world().get::<TextFont>(text).unwrap().font_size;
            if label.0 == "Descântec de foc" {
                saw_label = true;
                assert_eq!(font, bevy::text::FontSize::Px(15.));
            }
            if label.0 == "-5 mana" {
                saw_cost = true;
                assert_eq!(font, bevy::text::FontSize::Px(11.));
            }
            assert_text_ink_inside(&app, text, target);
        }
        assert!(
            saw_label && saw_cost,
            "real generic action factory label/cost"
        );
        tab(&mut app); // wrap to the approved reader
        tab(&mut app); // pause remains the next legacy control
        tab(&mut app); // the open action precedes categories
        assert_eq!(app.world().resource::<InputFocus>().get(), Some(button));
        assert_eq!(app.world().get::<Outline>(button).unwrap().color, GOLD);
        assert_eq!(
            app.world().resource::<CombatEffects>().0.checkpoint(),
            owner
        );
    }
}

/// Stage the actual production caption as well as canonical readable-body
/// bounds. This adapter is cfg(test), not a browser seam or copied factory.
fn stage_caption(mut commands: Commands, positions: Res<DuelPositions>, font: Res<UiFont>) {
    crate::arena::spawn_ground_distance_chip_for_layout_probe(&mut commands, &positions, &font);
}

fn fresh_phone_probe(width: u32, grown: bool, populated: bool) -> App {
    fresh_phone_probe_mode(width, grown, populated, false)
}

fn fresh_phone_probe_mode(width: u32, grown: bool, populated: bool, window_target: bool) -> App {
    fresh_phone_probe_scaled(width, grown, populated, window_target, 1.)
}

fn fresh_phone_probe_scaled(
    width: u32,
    grown: bool,
    populated: bool,
    window_target: bool,
    scale: f32,
) -> App {
    fresh_phone_probe_for_size(
        UVec2::new(width, 844),
        grown,
        populated,
        window_target,
        scale,
    )
}
fn fresh_phone_probe_for_size(
    size: UVec2,
    grown: bool,
    populated: bool,
    window_target: bool,
    scale: f32,
) -> App {
    let (width, height) = (size.x, size.y);
    let mut app = if window_target {
        cpu_hud_pointer_fixture_scaled(width, height, true, HeroPreset::UceniculSolomonar, scale)
    } else {
        cpu_hud_fixture(width, height, true, HeroPreset::UceniculSolomonar)
    };
    // CPU fixture previously omitted render's camera_system: target scale
    // stayed None and real Text2d shaping was skipped indefinitely. Register
    // the normal production system/resources/order, never camera-field values.
    // This is measurement plumbing, not a semantic layout RED or extra waits.
    app.init_resource::<bevy::render::texture::ManualTextureViews>()
        .add_systems(
            PostStartup,
            bevy::render::camera::camera_system.in_set(bevy::camera::CameraUpdateSystems),
        )
        .add_systems(
            PostUpdate,
            bevy::render::camera::camera_system
                .in_set(bevy::camera::CameraUpdateSystems)
                .before(bevy::asset::AssetEventSystems)
                .before(bevy::camera::visibility::update_frusta),
        );
    app.add_plugins(bevy::sprite::SpritePlugin);
    app.insert_resource(PhonePaletteState {
        open: Some(ActionCategory::Spells),
    });
    app.add_systems(
        Update,
        (
            handle_category_buttons,
            sync_phone_open_category,
            update_category_button_backgrounds,
            crate::combat::hud::update_log_text.after(crate::ui_widgets::ScrollInputSet),
        )
            .chain()
            .after(FocusNavigationSet),
    );
    app.world_mut().run_system_once(stage_caption).unwrap();
    let player = app
        .world_mut()
        .query_filtered::<Entity, With<PlayerFighter>>()
        .single(app.world())
        .unwrap();
    app.world_mut().get_mut::<Mana>(player).unwrap().current = 3;
    app.world_mut()
        .resource_mut::<crate::creation::PlayerCharacter>()
        .caster
        .current_mana = 3;
    let opponent = crate::roster::LADDER
        .iter()
        .find(|opponent| opponent.name == "Solomonar")
        .unwrap();
    let enemy = app
        .world_mut()
        .query_filtered::<Entity, With<EnemyFighter>>()
        .single(app.world())
        .unwrap();
    app.world_mut().entity_mut(enemy).insert((
        opponent.attrs,
        opponent.known_spells,
        Mana {
            current: 0,
            max: crate::character::stats::max_mana(&opponent.attrs),
        },
        crate::character::FighterName(opponent.name.into()),
    ));
    if grown {
        let mut effects = app.world_mut().resource_mut::<CombatEffects>();
        effects
            .0
            .apply(
                crate::combat::effects::TAUNT_HIT_PENALTY,
                CombatSide::Enemy,
                CombatSide::Player,
            )
            .unwrap();
        effects
            .0
            .apply(
                crate::combat::effects::GUARD,
                CombatSide::Enemy,
                CombatSide::Enemy,
            )
            .unwrap();
    }
    if populated {
        use crate::combat::engine::CombatEvent;
        let events = [
            CombatEvent::Cast {
                spell: SpellId::DescantecDeFoc,
                source: CombatSide::Player,
                target: CombatSide::Enemy,
                mana_paid: 5,
                dmg: 13,
                guarded: false,
            },
            CombatEvent::Cast {
                spell: SpellId::DescantecDeFoc,
                source: CombatSide::Enemy,
                target: CombatSide::Player,
                mana_paid: 5,
                dmg: 5,
                guarded: true,
            },
            CombatEvent::ManaRecovered { amount: 10 },
        ];
        for event in events {
            app.world_mut()
                .resource_mut::<crate::combat::hud::CombatLog>()
                .push(crate::combat::hud::log_line(
                    "Ucenicul Solomonar",
                    "Solomonar",
                    event,
                ));
        }
    }
    app
}

#[derive(Debug)]
struct PhoneGeometry {
    log: Rect,
    obstacles: std::collections::BTreeMap<String, Rect>,
}

fn phone_geometry(app: &mut App) -> PhoneGeometry {
    let letterbox = *app.world().resource::<LetterboxRect>();
    let log = app
        .world_mut()
        .query_filtered::<Entity, With<LogPanelRoot>>()
        .single(app.world())
        .unwrap();
    let mut obstacles = std::collections::BTreeMap::new();
    obstacles.insert(
        "stage".into(),
        Rect::from_corners(letterbox.position, letterbox.position + letterbox.size),
    );
    let fighters: Vec<_> = app.world_mut().query_filtered::<(&Transform, Has<PlayerFighter>),
        Or<(With<PlayerFighter>, With<EnemyFighter>)>>().iter(app.world())
        .map(|(transform, player)| (player, *transform)).collect();
    assert_eq!(fighters.len(), 2);
    for (player, transform) in fighters {
        obstacles.insert(
            format!("readable-{}", if player { "player" } else { "enemy" }),
            desktop_fit::readable_rect(transform.translation.truncate(), letterbox),
        );
    }
    let palette = app
        .world_mut()
        .query_filtered::<Entity, With<ActionBarRoot>>()
        .single(app.world())
        .unwrap();
    obstacles.insert("palette".into(), rect(app, palette));
    let strips: Vec<_> = app
        .world_mut()
        .query::<(
            Entity,
            &crate::combat::effect_ui::PhoneEffectStrip,
            &Node,
            &Visibility,
        )>()
        .iter(app.world())
        .map(|(entity, state, node, visibility)| {
            (
                entity,
                state.available,
                state.ready,
                node.display,
                *visibility,
            )
        })
        .collect();
    assert_eq!(strips.len(), 1);
    if app
        .world()
        .resource::<CombatEffects>()
        .0
        .iter()
        .next()
        .is_some()
    {
        let (entity, available, ready, display, visibility) = strips[0];
        assert!(
            ready && display == Display::Flex && visibility != Visibility::Hidden,
            "grown phone strip must genuinely be laid out in its existing band"
        );
        let band = available.expect("real stage-to-palette band");
        let strip = rect(app, entity);
        assert!(contains(band.inflate(0.5), strip));
        assert!(strip.intersect(obstacles["stage"]).is_empty());
        assert!(strip.intersect(obstacles["palette"]).is_empty());
        obstacles.insert("effect-strip".into(), strip);
        obstacles.insert("effect-band".into(), band);
    }
    let effects: Vec<_> = app
        .world_mut()
        .query::<(Entity, &crate::combat::effect_ui::EffectSummaryRow)>()
        .iter(app.world())
        .filter(|(_, row)| row.placement == crate::combat::effect_ui::SummaryPlacement::Phone)
        .map(|(entity, row)| (entity, row.side, row.instance.0))
        .collect();
    for (entity, side, instance) in effects {
        obstacles.insert(format!("effect-{side:?}-{instance}"), rect(app, entity));
    }
    let (bounds, transform, layout) = app
        .world_mut()
        .query_filtered::<(
            &bevy::camera::primitives::Aabb,
            &GlobalTransform,
            &bevy::text::TextLayoutInfo,
        ), With<crate::arena::GroundDistanceChip>>()
        .single(app.world())
        .unwrap();
    assert!(
        !layout.glyphs.is_empty(),
        "real staged caption glyphs, not a hand-sized proxy"
    );
    let top_left = Vec2::new(
        bounds.center.x - bounds.half_extents.x,
        bounds.center.y + bounds.half_extents.y,
    );
    assert!(layout.scale_factor.is_finite() && layout.scale_factor > 0.);
    for (index, glyph) in layout.glyphs.iter().enumerate() {
        let center = glyph.position / layout.scale_factor;
        let half = glyph.atlas_info.rect.size() / (2. * layout.scale_factor);
        if half.min_element() <= 0. {
            continue;
        }
        let corner = |offset: Vec2| {
            let p = top_left + Vec2::new(center.x + offset.x, -center.y + offset.y);
            crate::core::screen_point_for_world_point(
                transform.transform_point(p.extend(0.)).truncate(),
                letterbox,
            )
        };
        obstacles.insert(
            format!("ground-caption-ink-{index}"),
            Rect::from_corners(corner(-half), corner(half)),
        );
    }
    let min = transform.transform_point((bounds.center - bounds.half_extents).into());
    let max = transform.transform_point((bounds.center + bounds.half_extents).into());
    obstacles.insert(
        "ground-caption".into(),
        Rect::from_corners(
            crate::core::screen_point_for_world_point(min.truncate(), letterbox),
            crate::core::screen_point_for_world_point(max.truncate(), letterbox),
        ),
    );
    PhoneGeometry {
        log: rect(app, log),
        obstacles,
    }
}

fn intersection_area(a: Rect, b: Rect) -> f32 {
    let size = a.intersect(b).size().max(Vec2::ZERO);
    size.x * size.y
}

fn open_category_by_keyboard(app: &mut App, wanted: ActionCategory) {
    // Genuine Tab traversal, including the new optional reader; never a
    // focus setter or a false assumption that every stop is a category.
    let limit = app
        .world_mut()
        .query::<&crate::ui_widgets::focus::Focusable>()
        .iter(app.world())
        .count()
        + 2;
    for _ in 0..limit {
        let selected = app
            .world()
            .resource::<InputFocus>()
            .get()
            .and_then(|entity| app.world().get::<CategoryButton>(entity))
            .map(|button| button.category);
        if selected == Some(wanted) {
            enter(app);
            assert_eq!(
                app.world().resource::<PhonePaletteState>().open,
                Some(wanted)
            );
            return;
        }
        tab(app);
    }
    panic!("category {wanted:?} unreachable through real Tab order");
}

#[test]
fn spells_phone_pool_growth_preserves_projection_without_worsening_real_collisions() {
    let mut worsening = Vec::new();
    for (width, grown, populated) in [320, 390, 430].into_iter().flat_map(|width| {
        [false, true]
            .into_iter()
            .flat_map(move |grown| [false, true].map(|populated| (width, grown, populated)))
    }) {
        let mut app = fresh_phone_probe_scaled(width, grown, populated, true, 1.);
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
        // Two valid fixture states exercise the real growth/membership path.
        // Positive base magic with an empty book is explicitly supported.
        // Nothing disables the log authority, edits bounds, or changes clocks.
        let fighters: Vec<_> = app
            .world_mut()
            .query_filtered::<Entity, Or<(With<PlayerFighter>, With<EnemyFighter>)>>()
            .iter(app.world())
            .collect();
        for entity in &fighters {
            app.world_mut()
                .entity_mut(*entity)
                .insert(crate::spells::KnownSpells::EMPTY);
        }
        app.world_mut()
            .resource_mut::<crate::creation::PlayerCharacter>()
            .caster
            .known = crate::spells::KnownSpells::EMPTY;
        app.add_systems(
            Update,
            rebuild_action_bar_on_breakpoint_change
                .after(update_action_buttons)
                .before(sync_phone_open_category),
        );
        for _ in 0..17 {
            app.update();
        }
        open_category_by_keyboard(&mut app, ActionCategory::Utility);
        let before = readable_phone_geometry(&mut app, banner);
        let original_log = app
            .world_mut()
            .query_filtered::<Entity, With<LogPanelRoot>>()
            .single(app.world())
            .unwrap();
        let original_text = text_descendants(&app, original_log);
        let original_projection = app.world().get::<Text>(original_text[0]).unwrap().0.clone();
        // Train fixture data only; production roster/new-run training is tested
        // separately. Same pools, names, poses, owner, log and native frame loop.
        for entity in &fighters {
            app.world_mut()
                .entity_mut(*entity)
                .insert(crate::spells::KnownSpells::FIRE);
        }
        app.world_mut()
            .resource_mut::<crate::creation::PlayerCharacter>()
            .caster
            .known = crate::spells::KnownSpells::FIRE;
        for _ in 0..17 {
            app.update();
        }
        open_category_by_keyboard(&mut app, ActionCategory::Spells);
        let after = readable_phone_geometry(&mut app, banner);
        let hud = app
            .world_mut()
            .query_filtered::<Entity, With<crate::combat::hud::HudScreen>>()
            .single(app.world())
            .unwrap();
        assert_eq!(
            before.log.min.y,
            rect(&app, hud).min.y + 96.,
            "measured legacy before shift"
        );
        assert_eq!(before.log.width(), after.log.width());
        // The rejected full-height assumption is superseded ONLY by the
        // approved bounded reader; exact source projection/font/entities stay.
        assert_eq!(text_descendants(&app, original_log), original_text);
        assert_eq!(
            app.world().get::<Text>(original_text[0]).unwrap().0,
            original_projection
        );
        assert_eq!(
            app.world()
                .get::<TextFont>(original_text[0])
                .unwrap()
                .font_size,
            bevy::text::FontSize::Px(15.)
        );
        if populated {
            assert!(
                after.log.height() < before.log.height(),
                "measured full-height infeasibility requires the approved reader, not a false full-fit claim"
            );
        }
        let window = Rect::from_corners(Vec2::ZERO, Vec2::new(width as f32, 844.));
        assert!(
            contains(window, after.log),
            "same full log must fit the viewport"
        );
        let names: std::collections::BTreeSet<_> = before
            .obstacles
            .keys()
            .chain(after.obstacles.keys())
            .collect();
        for name in names {
            // Membership legitimately replaces Utility by Cast controls; check
            // the UNION, counting absent geometry as zero, including NEW nodes.
            let old_rect = before.obstacles.get(name);
            let new_rect = after.obstacles.get(name);
            let old_area = old_rect.map_or(0., |rect| intersection_area(before.log, *rect));
            let new_area = new_rect.map_or(0., |rect| intersection_area(after.log, *rect));
            eprintln!(
                "SPELLS_PHONE_DELTA width={width} grown={grown} populated={populated} obstacle={name} BEFORE_log={:?} BEFORE_obstacle={old_rect:?} BEFORE_area={old_area} AFTER_log={:?} AFTER_obstacle={new_rect:?} AFTER_area={new_area}",
                before.log, after.log
            );
            if new_area > old_area {
                worsening.push(format!("width={width} grown={grown} populated={populated} {name}: {old_area}->{new_area}; before={before:?}; after={after:?}"));
            }
        }
        let text = app
            .world_mut()
            .query_filtered::<Entity, With<crate::combat::hud::LogText>>()
            .single(app.world())
            .unwrap();
        let region = app
            .world()
            .get::<crate::combat::hud::BoundedPhoneLog>(original_log)
            .unwrap();
        let inner = app.world().get::<ComputedNode>(region.viewport).unwrap();
        let inner_rect = Rect::from_center_size(
            app.world()
                .get::<UiGlobalTransform>(region.viewport)
                .unwrap()
                .translation,
            inner.size(),
        );
        let clip = app.world().get::<CalculatedClip>(text).unwrap().clip;
        assert_eq!(clip.min.y, inner_rect.min.y);
        assert_eq!(clip.max.y, inner_rect.max.y);
        // Complete SAME-VIEW line/all-glyph reachability is the dedicated
        // real key/wheel/touch 24-profile reader proof, not this false old
        // “entire unscrolled text ink inside root” premise.
    }
    assert!(
        worsening.is_empty(),
        "STOP: anchor introduced/worsened collision; no further reflow authorized: {worsening:#?}"
    );
}

fn stage_probe_rendered_fighters(
    mut commands: Commands,
    server: Res<AssetServer>,
    hero: Res<crate::creation::PlayerCharacter>,
    player: Single<Entity, With<PlayerFighter>>,
    enemy: Single<Entity, With<EnemyFighter>>,
) {
    crate::cutout::spawn_character_definition_rig(
        &mut commands,
        *player,
        &hero.definition,
        Some(&server),
        false,
        None,
        None,
    );
    let opponent = crate::roster::LADDER
        .iter()
        .find(|p| p.name == "Solomonar")
        .unwrap();
    assert_eq!(
        opponent.cutout_template,
        crate::cutout::CutoutTemplate::Human
    );
    let mut equipment = crate::items::Equipment::default();
    for &id in opponent.equipment {
        equipment.equip(id);
    }
    crate::cutout::spawn_equipped_accent_rig_for_layout_probe(
        &mut commands,
        *enemy,
        crate::cutout::human_template(),
        &server,
        &equipment,
        opponent.accent_hue,
    );
}

fn readable_phone_geometry(app: &mut App, banner: (Entity, Entity)) -> PhoneGeometry {
    let camera = app
        .world_mut()
        .query_filtered::<Entity, With<Camera>>()
        .single(app.world())
        .unwrap();
    assert!(app.world().get::<IsDefaultUiCamera>(camera).is_some());
    let viewport = app.world().resource::<ViewportInfo>();
    let fallback = UVec2::new(viewport.width as u32, viewport.height as u32);
    let requested = app
        .world_mut()
        .query_filtered::<&Window, With<bevy::window::PrimaryWindow>>()
        .single(app.world())
        .map(|window| {
            UVec2::new(
                window.resolution.physical_width(),
                window.resolution.physical_height(),
            )
        })
        .unwrap_or(fallback);
    assert!(requested.min_element() > 0);
    // Validate propagated routing for EVERY laid-out UI node before consuming
    // any root/background/glyph bounds. No manually assigned computed values.
    for (entity, node, target, info) in app
        .world_mut()
        .query::<(
            Entity,
            &ComputedNode,
            &bevy::ui::ComputedUiTargetCamera,
            &bevy::ui::ComputedUiRenderTargetInfo,
        )>()
        .iter(app.world())
    {
        if node.size().min_element() <= 0. {
            continue;
        }
        assert_eq!(target.get(), Some(camera), "real camera routing {entity}");
        assert_eq!(
            info.physical_size(),
            requested,
            "real target dimensions {entity}"
        );
        assert!(info.scale_factor().is_finite() && info.scale_factor() > 0.);
    }
    let banner_target = app
        .world()
        .get::<bevy::ui::ComputedUiTargetCamera>(banner.0)
        .unwrap();
    assert_eq!(banner_target.get(), Some(camera));
    assert_eq!(
        app.world()
            .get::<bevy::ui::ComputedUiRenderTargetInfo>(banner.0)
            .unwrap()
            .physical_size(),
        requested
    );
    let mut geometry = phone_geometry(app);
    let panels: Vec<_> = app
        .world_mut()
        .query::<(Entity, &FighterPanelRoot)>()
        .iter(app.world())
        .map(|(entity, side)| (entity, side.0))
        .collect();
    for (entity, side) in panels {
        geometry
            .obstacles
            .insert(format!("status-{side:?}"), rect(app, entity));
    }
    let pause = app
        .world_mut()
        .query_filtered::<Entity, With<crate::combat::pause::PauseButton>>()
        .single(app.world())
        .unwrap();
    geometry
        .obstacles
        .insert("pause-control".into(), rect(app, pause));
    assert_ne!(
        *app.world().get::<Visibility>(banner.0).unwrap(),
        Visibility::Hidden
    );
    assert!(
        app.world()
            .get::<BackgroundColor>(banner.0)
            .unwrap()
            .0
            .alpha()
            > 0.
    );
    geometry
        .obstacles
        .insert("announcer-background".into(), rect(app, banner.0));
    assert!(
        !ink_rects(app, banner.1).is_empty(),
        "actual production announcer glyphs"
    );
    let log = app
        .world_mut()
        .query_filtered::<Entity, With<LogPanelRoot>>()
        .single(app.world())
        .unwrap();
    let log_text = text_descendants(app, log);
    let texts: Vec<_> = app
        .world_mut()
        .query::<(Entity, &Text, &ComputedNode, &TextColor)>()
        .iter(app.world())
        .filter(|(e, _, node, color)| {
            !log_text.contains(e) && node.size().min_element() > 0. && color.0.alpha() > 0.
        })
        .map(|(entity, text, _, _)| (entity, text.0.clone()))
        .collect();
    for (entity, text) in texts {
        for (index, ink) in ink_rects(app, entity).into_iter().enumerate() {
            geometry
                .obstacles
                .insert(format!("ui-ink/{text}/{index}"), ink);
        }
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
        .map(|(e, _, bounds, transform)| (e, bounds.copied(), *transform))
        .collect();
    let mut rendered_parts = 0;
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
        let bounds = bounds.expect("actual loaded sprite bounds, not a readable-size proxy");
        let mut corners = Vec::new();
        for x in [-1., 1.] {
            for y in [-1., 1.] {
                let point = bounds.center + bounds.half_extents * Vec3A::new(x, y, 0.);
                corners.push(crate::core::screen_point_for_world_point(
                    transform.transform_point(point.into()).truncate(),
                    letterbox,
                ));
            }
        }
        let min = corners
            .iter()
            .copied()
            .fold(Vec2::splat(f32::INFINITY), Vec2::min);
        let max = corners
            .iter()
            .copied()
            .fold(Vec2::splat(f32::NEG_INFINITY), Vec2::max);
        geometry.obstacles.insert(
            format!("rendered-{side}-{entity}"),
            Rect::from_corners(min, max),
        );
        rendered_parts += 1;
    }
    assert!(
        rendered_parts > 20,
        "both real production rigs including authored gear"
    );
    geometry
}

#[test]
fn spells_phone_upper_interval_needs_bounded_reader_not_a_false_full_height_claim() {
    let mut failures = Vec::new();
    let mut genuine_full_height_deficits = 0;
    for (width, grown, populated) in [320, 390, 430].into_iter().flat_map(|width| {
        [false, true]
            .into_iter()
            .flat_map(move |grown| [false, true].map(|populated| (width, grown, populated)))
    }) {
        let mut app = fresh_phone_probe_scaled(width, grown, populated, true, 1.);
        app.world_mut()
            .run_system_once(stage_probe_rendered_fighters)
            .unwrap();
        // Legal production introduction, not a shortened test banner. One real
        // counterexample suffices to STOP; no claim to all-pool coverage.
        let banner = crate::announcer::stage_banner_for_layout_probe(
            app.world_mut(),
            crate::announcer::LineKey::FightStart,
            0,
            "Ucenicul Solomonar",
            "Solomonar",
            0,
        );
        let fighters: Vec<_> = app
            .world_mut()
            .query_filtered::<Entity, Or<(With<PlayerFighter>, With<EnemyFighter>)>>()
            .iter(app.world())
            .collect();
        for entity in &fighters {
            app.world_mut()
                .entity_mut(*entity)
                .insert(crate::spells::KnownSpells::EMPTY);
        }
        app.world_mut()
            .resource_mut::<crate::creation::PlayerCharacter>()
            .caster
            .known = crate::spells::KnownSpells::EMPTY;
        app.add_systems(
            Update,
            rebuild_action_bar_on_breakpoint_change
                .after(update_action_buttons)
                .before(sync_phone_open_category),
        );
        for _ in 0..17 {
            app.update();
        }
        open_category_by_keyboard(&mut app, ActionCategory::Utility);
        let before = readable_phone_geometry(&mut app, banner);
        for entity in &fighters {
            app.world_mut()
                .entity_mut(*entity)
                .insert(crate::spells::KnownSpells::FIRE);
        }
        app.world_mut()
            .resource_mut::<crate::creation::PlayerCharacter>()
            .caster
            .known = crate::spells::KnownSpells::FIRE;
        for _ in 0..17 {
            app.update();
        }
        open_category_by_keyboard(&mut app, ActionCategory::Spells);
        let after = readable_phone_geometry(&mut app, banner);
        // Bounded height is intentionally NOT the old full-height claim.
        // Original genuine infeasibility remains an explicit negative proof.
        let viewport = app.world().resource::<ViewportInfo>();
        let window = Rect::from_corners(Vec2::ZERO, Vec2::new(viewport.width, viewport.height));
        assert!(contains(window, after.log));
        for (name, new_rect) in &after.obstacles {
            let old_rect = before.obstacles.get(name).copied();
            let old_area = old_rect.map_or(0., |r| intersection_area(before.log, r));
            let new_area = intersection_area(after.log, *new_rect);
            eprintln!(
                "UPPER_READABLE_DELTA width={width} grown={grown} populated={populated} obstacle={name:?} BEFORE_rect={old_rect:?} BEFORE_area={old_area} AFTER_rect={new_rect:?} AFTER_area={new_area}"
            );
        }
        let stage = after.obstacles["stage"];
        eprintln!(
            "UPPER_WINDOW width={width} grown={grown} populated={populated} WINDOW={window:?} BANNER_FONT={:?} BANNER_BACKGROUND_ALPHA={}",
            app.world().get::<TextFont>(banner.1).unwrap().font_size,
            app.world()
                .get::<BackgroundColor>(banner.0)
                .unwrap()
                .0
                .alpha()
        );
        // Existing8px clearance. No obstacle or interval depends on the log's Y.
        let mut intervals = vec![(8., stage.min.y - 8.)];
        for (name, obstacle) in &after.obstacles {
            if name == "stage"
                || obstacle.max.x <= after.log.min.x
                || obstacle.min.x >= after.log.max.x
            {
                continue;
            }
            let mut next = Vec::new();
            for (lo, hi) in intervals {
                if obstacle.max.y + 8. <= lo || obstacle.min.y - 8. >= hi {
                    next.push((lo, hi));
                } else {
                    if obstacle.min.y - 8. > lo {
                        next.push((lo, obstacle.min.y - 8.));
                    }
                    if obstacle.max.y + 8. < hi {
                        next.push((obstacle.max.y + 8., hi));
                    }
                }
            }
            intervals = next;
        }
        let available = intervals.iter().map(|(lo, hi)| hi - lo).fold(0., f32::max);
        eprintln!(
            "UPPER_INTERVAL width={width} grown={grown} populated={populated} REQUIRED={} AVAILABLE={available} INTERVALS={intervals:?} BANNER={:?} BANNER_TEXT={:?} BEFORE={before:?} AFTER={after:?}",
            after.log.height(),
            after.obstacles["announcer-background"],
            app.world().get::<Text>(banner.1).unwrap().0
        );
        if populated {
            assert!(
                before.log.height() > available,
                "old full-height hypothesis still genuinely infeasible"
            );
            genuine_full_height_deficits += 1;
        }
        if available < after.log.height() + 2. * crate::ui_widgets::focus::FOCUS_RING_OUTSET {
            failures.push(format!(
                "{width}/{grown}/{populated}: required{} available{available} shortfall{}",
                after.log.height(),
                after.log.height() - available
            ));
        }
    }
    assert_eq!(genuine_full_height_deficits, 6);
    assert!(
        failures.is_empty(),
        "bounded outline must really fit the measured upper interval: {failures:?}"
    );
}

#[test]
fn spells_phone_pointer_broadcast_must_not_move_log_from_other_pane() {
    let mut violations = Vec::new();
    for touch in [false, true] {
        let mut app = fresh_phone_probe_mode(390, true, true, true);
        let input_window = app
            .world_mut()
            .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
            .single(app.world())
            .unwrap();
        let camera = app
            .world_mut()
            .query_filtered::<Entity, With<Camera>>()
            .single(app.world())
            .unwrap();
        app.world_mut().entity_mut(camera).insert(IsDefaultUiCamera);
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
        let geometry = readable_phone_geometry(&mut app, banner);
        let strip = geometry.obstacles["effect-strip"];
        let (outer, inner) = app
            .world_mut()
            .query::<(Entity, &crate::combat::hud::BoundedPhoneLog)>()
            .single(app.world())
            .map(|(entity, log)| (entity, log.viewport))
            .unwrap();
        let group = app
            .world()
            .get::<crate::combat::hud::BoundedPhoneLog>(outer)
            .unwrap()
            .focus_group;
        let hud = app
            .world_mut()
            .query_filtered::<Entity, With<crate::combat::hud::HudScreen>>()
            .single(app.world())
            .unwrap();
        assert_eq!(
            rect(&app, group),
            rect(&app, hud),
            "wrapper preserves exact HUD coordinate rect"
        );
        assert_eq!(app.world().get::<ChildOf>(group).unwrap().parent(), hud);
        assert_eq!(app.world().get::<ChildOf>(outer).unwrap().parent(), group);
        let pick = app.world().get::<bevy::picking::Pickable>(group).unwrap();
        assert!(!pick.should_block_lower && !pick.is_hoverable);
        assert!(
            app.world()
                .get::<crate::ui_widgets::Scrollable>(group)
                .is_none()
        );
        assert_eq!(
            app.world().get::<Node>(group).unwrap().overflow,
            Overflow::default()
        );
        assert_eq!(
            app.world().get::<ScrollPosition>(group).unwrap().0,
            Vec2::ZERO
        );
        assert_eq!(
            app.world().get::<BackgroundColor>(group).unwrap().0.alpha(),
            0.
        );
        assert!(app.world().get::<ImageNode>(group).is_none());
        assert!(app.world().get::<Interaction>(group).is_none());
        assert!(
            app.world()
                .get::<bevy::a11y::AccessibilityNode>(group)
                .is_none()
        );
        assert!(
            app.world()
                .get::<crate::ui_widgets::focus::TabGroup>(outer)
                .is_none()
        );
        let info = app
            .world()
            .get::<bevy::ui::ComputedUiRenderTargetInfo>(inner)
            .unwrap();
        assert_eq!(info.physical_size(), UVec2::new(390, 844));
        assert_eq!(
            app.world().get::<Node>(inner).unwrap().overflow,
            Overflow::scroll_y()
        );
        assert!(app.world().get::<Button>(outer).is_none());
        assert_eq!(
            app.world()
                .get::<bevy::a11y::AccessibilityNode>(outer)
                .unwrap()
                .role(),
            accesskit::Role::Log
        );
        // Actual InputPlugin messages, not ButtonInput/focus/scroll setters.
        for state in [
            bevy::input::ButtonState::Pressed,
            bevy::input::ButtonState::Released,
        ] {
            app.world_mut()
                .write_message(bevy::input::keyboard::KeyboardInput {
                    key_code: KeyCode::Tab,
                    logical_key: bevy::input::keyboard::Key::Tab,
                    state,
                    text: None,
                    repeat: false,
                    window: input_window,
                });
            app.update();
        }
        assert_eq!(app.world().resource::<InputFocus>().get(), Some(outer));
        eprintln!(
            "LOG_FOCUS_GEOMETRY wrapper_scroll={:?} wrapper={:?} hud={:?} log_before={:?} log_after={:?}",
            app.world().get::<ScrollPosition>(group).unwrap().0,
            rect(&app, group),
            rect(&app, hud),
            geometry.log,
            rect(&app, outer)
        );
        assert_eq!(
            app.world().get::<ScrollPosition>(group).unwrap().0,
            Vec2::ZERO,
            "validate inert wrapper AFTER real Tab BEFORE any pointer input"
        );
        assert_eq!(
            app.world().get::<ScrollPosition>(hud).unwrap().0,
            Vec2::ZERO,
            "raw HUD offset remains zero after real Tab"
        );
        assert_eq!(
            rect(&app, outer),
            geometry.log,
            "focus must not move the authoritative log placement"
        );
        let outlined = rect(&app, outer).inflate(crate::ui_widgets::focus::FOCUS_RING_OUTSET);
        let banner_rect = geometry.obstacles["announcer-background"];
        eprintln!(
            "LOG_FOCUS_CLEARANCE banner_gap={} stage_gap={}",
            outlined.min.y - banner_rect.max.y,
            geometry.obstacles["stage"].min.y - outlined.max.y
        );
        // Pointer verdict requires actual nonoverlapping/full-visible geometry;
        // exact clearance/rounding is recorded, not claimed all12 acceptance.
        assert!(outlined.intersect(banner_rect).is_empty());
        assert!(outlined.intersect(geometry.obstacles["stage"]).is_empty());
        assert!(contains(
            Rect::from_corners(Vec2::ZERO, Vec2::new(390., 844.)),
            outlined
        ));
        let before = app.world().get::<ScrollPosition>(inner).unwrap().0.y;
        assert!(
            before > 24.,
            "actual initial resolved bottom, not a forced offset"
        );
        let text = app
            .world_mut()
            .query_filtered::<Entity, With<crate::combat::hud::LogText>>()
            .single(app.world())
            .unwrap();
        let before_text = rect(&app, text);
        let point = strip.center();
        if touch {
            for (phase, position) in [
                (
                    bevy::input::touch::TouchPhase::Started,
                    point + Vec2::new(0., 12.),
                ),
                (
                    bevy::input::touch::TouchPhase::Moved,
                    point - Vec2::new(0., 12.),
                ),
            ] {
                assert!(strip.contains(position));
                let event = bevy::input::touch::TouchInput {
                    phase,
                    position,
                    window: input_window,
                    force: None,
                    id: 181,
                };
                // Winit emits the aggregate WindowEvent for picking and the
                // same typed event for InputPlugin. Neither hover nor hit is injected.
                app.world_mut()
                    .write_message(bevy::window::WindowEvent::TouchInput(event));
                app.world_mut().write_message(event);
                app.update();
            }
        } else {
            let moved = bevy::window::CursorMoved {
                window: input_window,
                position: point,
                delta: None,
            };
            app.world_mut()
                .write_message(bevy::window::WindowEvent::CursorMoved(moved.clone()));
            app.world_mut().write_message(moved);
            let wheel = bevy::input::mouse::MouseWheel {
                unit: bevy::input::mouse::MouseScrollUnit::Pixel,
                x: 0.,
                y: 24.,
                window: input_window,
                phase: bevy::input::touch::TouchPhase::Moved,
            };
            app.world_mut()
                .write_message(bevy::window::WindowEvent::MouseWheel(wheel));
            app.world_mut().write_message(wheel);
            app.update();
        }
        let pointer_id = if touch {
            bevy::picking::pointer::PointerId::Touch(181)
        } else {
            bevy::picking::pointer::PointerId::Mouse
        };
        let (hit, location) = app
            .world_mut()
            .query::<(
                &bevy::picking::pointer::PointerId,
                &bevy::picking::pointer::PointerInteraction,
                &bevy::picking::pointer::PointerLocation,
            )>()
            .iter(app.world())
            .find(|(id, ..)| **id == pointer_id)
            .map(|(_, hits, location)| {
                (
                    hits.get_nearest_hit().map(|(entity, _)| *entity),
                    location.location().cloned(),
                )
            })
            .expect("actual engine pointer entity");
        let hit = hit.expect("actual engine picking hit, never missing-hit no-op GREEN");
        assert!(
            app.world()
                .resource::<bevy::picking::hover::HoverMap>()
                .0
                .get(&pointer_id)
                .unwrap()
                .contains_key(&hit)
        );
        let mut ancestor = hit;
        while app
            .world()
            .get::<crate::combat::effect_ui::PhoneEffectStrip>(ancestor)
            .is_none()
        {
            ancestor = app
                .world()
                .get::<ChildOf>(ancestor)
                .expect("actual hit belongs to other pane")
                .parent();
        }
        eprintln!(
            "LOG_REAL_POINTER_HIT id={pointer_id:?} hit={hit} location={location:?} strip_ancestor={ancestor}"
        );
        let after = app.world().get::<ScrollPosition>(inner).unwrap().0.y;
        let after_text = rect(&app, text);
        eprintln!(
            "LOG_POINTER_BROADCAST touch={touch} point={point:?} other_pane={strip:?} log={:?} clip={:?} before={before} after={after} text_before={before_text:?} text_after={after_text:?} focus={:?}",
            geometry.log,
            rect(&app, inner),
            app.world().resource::<InputFocus>().get()
        );
        assert_eq!(
            app.world().get::<ScrollPosition>(group).unwrap().0,
            Vec2::ZERO,
            "required default wrapper offset remains inert after real input"
        );
        assert_eq!(
            app.world().get::<ScrollPosition>(hud).unwrap().0,
            Vec2::ZERO,
            "raw HUD offset remains zero after real pointer input"
        );
        if (after - before).abs() > 0.5 || (after_text.min.y - before_text.min.y).abs() > 0.5 {
            violations.push(format!(
                "touch={touch} input over effect strip moved focused log {before}->{after}"
            ));
        }
    }
    assert!(
        violations.is_empty(),
        "STOP: cross-pane broadcast; routing amendment needed before any shared-routing edit: {violations:?}"
    );
}

#[test]
fn spells_phone_mana_labels_do_not_overlap_the_log() {
    let mut overlaps = Vec::new();
    for (width, grown) in [320, 390, 430]
        .into_iter()
        .flat_map(|width| [false, true].map(|grown| (width, grown)))
    {
        let mut app = fresh_phone_probe(width, grown, true);
        for _ in 0..17 {
            app.update();
        }
        let logs: Vec<_> = app
            .world_mut()
            .query_filtered::<Entity, With<LogPanelRoot>>()
            .iter(app.world())
            .map(|entity| rect(&app, entity))
            .collect();
        assert_eq!(logs.len(), 1);
        let rows: Vec<_> = app
            .world_mut()
            .query::<(Entity, &PoolRow, &Node)>()
            .iter(app.world())
            .filter(|(_, row, _)| row.pool == Pool::Mana)
            .map(|(entity, row, node)| (entity, row.side, node.display))
            .collect();
        assert_eq!(rows.len(), 2);
        for (entity, side, display) in rows {
            assert_eq!(display, Display::Flex, "trained mana0 must stay visible");
            let outer = rect(&app, entity);
            for text in text_descendants(&app, entity) {
                let label = app.world().get::<Text>(text).unwrap();
                assert_eq!(
                    label.0,
                    if side == CombatSide::Player {
                        "Mana 3/50"
                    } else {
                        "Mana 0/80"
                    }
                );
                assert_eq!(
                    app.world().get::<TextFont>(text).unwrap().font_size,
                    bevy::text::FontSize::Px(16.)
                );
                let alpha = app.world().get::<TextColor>(text).unwrap().0.alpha();
                assert!(alpha.is_finite() && alpha >= 0.99);
                assert_text_ink_inside(&app, text, outer);
                let ink = ink_rects(&app, text);
                let overlap = ink.iter().any(|glyph| !glyph.intersect(logs[0]).is_empty());
                eprintln!(
                    "SPELLS_MANA_LOG width={width} grown={grown} side={side:?} value={} font16 row={outer:?} log={:?} ink={ink:?} overlap={overlap}",
                    label.0, logs[0]
                );
                if overlap {
                    overlaps.push((width, side, outer, logs[0]));
                }
            }
        }
        let labels = app
            .world_mut()
            .query::<&HudLabel>()
            .iter(app.world())
            .filter(|label| {
                matches!(
                    label,
                    HudLabel::Pool {
                        pool: Pool::Mana,
                        ..
                    }
                )
            })
            .count();
        assert_eq!(labels, 2);
    }
    assert!(
        overlaps.is_empty(),
        "new mana glyphs intersect the existing log: {overlaps:?}"
    );
}

#[test]
fn spells_phone_nongrowth_restores_exact_legacy_node_and_ten_five_membership() {
    for width in [320, 390, 430] {
        let mut app = cpu_hud_fixture(width, 844, true, HeroPreset::Voinicul);
        app.init_resource::<PhonePaletteState>();
        app.add_systems(
            Update,
            (
                crate::combat::hud::update_log_text.after(crate::ui_widgets::ScrollInputSet),
                update_category_button_backgrounds,
            ),
        );
        let opponent = &crate::roster::LADDER[0];
        let enemy = app
            .world_mut()
            .query_filtered::<Entity, With<EnemyFighter>>()
            .single(app.world())
            .unwrap();
        app.world_mut().entity_mut(enemy).insert((
            opponent.attrs,
            Mana::full(&opponent.attrs),
            opponent.known_spells,
        ));
        assert!(
            opponent.attrs.magie > 0 && opponent.known_spells.is_empty(),
            "positive untrained NPC must not expose mana"
        );
        app.world_mut()
            .resource_mut::<crate::combat::hud::CombatLog>()
            .push("Făt-Frumos lovește. Hoțul păstrează garda.");
        let log = app
            .world_mut()
            .query_filtered::<Entity, With<LogPanelRoot>>()
            .single(app.world())
            .unwrap();
        let before = app.world().get::<Node>(log).unwrap().clone();
        for _ in 0..17 {
            app.update();
        }
        assert_eq!(
            app.world().get::<Node>(log).unwrap(),
            &before,
            "nongrowth means every legacy placement/limit field stays exact"
        );
        let root = app
            .world_mut()
            .query_filtered::<Entity, With<crate::combat::hud::HudScreen>>()
            .single(app.world())
            .unwrap();
        assert_eq!(app.world().get::<ChildOf>(log).unwrap().parent(), root);
        assert_eq!(
            app.world_mut()
                .query::<&CategoryButton>()
                .iter(app.world())
                .count(),
            5
        );
        assert!(
            app.world_mut()
                .query::<(&PoolRow, &Node)>()
                .iter(app.world())
                .filter(|(row, _)| row.pool == Pool::Mana)
                .all(|(_, node)| node.display == Display::None)
        );
        let player = app.world().resource::<crate::creation::PlayerCharacter>();
        let descriptors = generate_action_descriptors(
            &DescriptorContext::spawn_placeholder().with_caster(player.attributes, player.caster),
        );
        assert_eq!(descriptors.len(), 10);
        assert_eq!(banner_required_height(&descriptors), 610.);
    }
}
