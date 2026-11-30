//! Read-only CPU production HUD layout probe; no GPU/capture/baseline changes.
#[path = "shove_recovery.rs"]
mod recovery;
#[path = "spells_layout.rs"]
mod spells;
#[path = "taunt_layout.rs"]
mod taunt;
use super::*;
use crate::combat::hud::{FighterPanelRoot, LogPanelRoot};
use crate::core::logical_node_rect;
use bevy::ecs::system::RunSystemOnce;

fn cpu_hud(width: u32, height: u32) -> App {
    cpu_hud_mode(width, height, false)
}

fn cpu_hud_mode(width: u32, height: u32, is_mobile: bool) -> App {
    cpu_hud_hero(
        width,
        height,
        is_mobile,
        crate::creation::HeroPreset::Voinicul,
    )
}

fn cpu_hud_hero(
    width: u32,
    height: u32,
    is_mobile: bool,
    preset: crate::creation::HeroPreset,
) -> App {
    let mut app = cpu_hud_fixture(width, height, is_mobile, preset);
    for _ in 0..12 {
        app.update();
    }
    app
}

/// The same fixture before its ordinary first layout. Read-only before/after
/// observations need no disabled authority, clock setter, or forced bounds.
fn cpu_hud_fixture(
    width: u32,
    height: u32,
    is_mobile: bool,
    preset: crate::creation::HeroPreset,
) -> App {
    cpu_hud_fixture_mode(width, height, is_mobile, preset, false, 1.)
}

fn cpu_hud_pointer_fixture_scaled(
    width: u32,
    height: u32,
    is_mobile: bool,
    preset: crate::creation::HeroPreset,
    scale: f32,
) -> App {
    cpu_hud_fixture_mode(width, height, is_mobile, preset, true, scale)
}

fn cpu_hud_fixture_mode(
    width: u32,
    height: u32,
    is_mobile: bool,
    preset: crate::creation::HeroPreset,
    window_target: bool,
    scale: f32,
) -> App {
    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        AssetPlugin::default(),
        bevy::input::InputPlugin,
        bevy::input_focus::InputFocusPlugin,
        bevy::input_focus::InputDispatchPlugin,
        bevy::a11y::AccessibilityPlugin,
        bevy::picking::DefaultPickingPlugins,
        WindowPlugin {
            primary_window: window_target.then(|| Window {
                resolution: bevy::window::WindowResolution::new(
                    (width as f32 * scale).round() as u32,
                    (height as f32 * scale).round() as u32,
                )
                .with_scale_factor_override(scale),
                ..default()
            }),
            exit_condition: bevy::window::ExitCondition::DontExit,
            ..default()
        },
        bevy::transform::TransformPlugin,
        bevy::image::ImagePlugin::default(),
        bevy::image::TextureAtlasPlugin,
        bevy::mesh::MeshPlugin,
        bevy::camera::CameraPlugin,
        bevy::text::TextPlugin,
        bevy::ui::UiPlugin,
    ));
    app.add_plugins(bevy::state::app::StatesPlugin);
    app.insert_state(crate::core::GameState::Fight);
    app.add_plugins((
        crate::ui_widgets::focus::FocusNavigationPlugin,
        crate::combat::effect_ui::EffectUiPlugin,
    ));
    let font = app
        .world_mut()
        .resource_mut::<Assets<Font>>()
        .add(Font::from_bytes(
            include_bytes!("../../../../assets/fonts/Alegreya-Variable.ttf").to_vec(),
        ));
    app.insert_resource(UiFont { font });
    app.init_resource::<PanelTexture>();
    app.init_resource::<crate::theme::Palette>();
    app.init_resource::<crate::settings::AccessibilityPreferences>();
    app.init_resource::<ExtraDescriptors>();
    app.init_resource::<ActionPictograms>();
    app.init_resource::<CombatEffects>();
    app.init_resource::<CombatPresentation>();
    app.insert_resource(DuelPositions::starting());
    app.insert_resource(CombatTurn {
        side: CombatSide::Player,
        over: false,
    });
    app.insert_resource(ViewportInfo {
        width: width as f32,
        height: height as f32,
        is_mobile,
    });
    // Preserve every existing desktop case's geometry; phone mode uses the
    // ordinary390x844-style 4:3 stage and full-height viewport, not a new HUD.
    app.insert_resource(if is_mobile {
        let stage_height = width as f32 * crate::core::LOGICAL_HEIGHT / crate::core::LOGICAL_WIDTH;
        LetterboxRect {
            position: Vec2::new(0.0, (height as f32 - stage_height) / 2.0),
            size: Vec2::new(width as f32, stage_height),
        }
    } else {
        LetterboxRect {
            position: Vec2::ZERO,
            size: Vec2::new(width as f32, height as f32),
        }
    });
    let camera = app
        .world_mut()
        .spawn((
            Camera2d,
            if window_target {
                bevy::camera::RenderTarget::Window(bevy::window::WindowRef::Primary)
            } else {
                bevy::camera::RenderTarget::None {
                    size: UVec2::new(width, height),
                }
            },
        ))
        .id();
    if window_target {
        app.world_mut().entity_mut(camera).insert(IsDefaultUiCamera);
    }
    let attributes = preset.attributes();
    let caster = crate::spells::CasterState::new_hero(&attributes);
    app.insert_resource(crate::creation::PlayerCharacter {
        caster,
        name: preset.name().into(),
        attributes,
        appearance: preset.appearance(),
        definition: crate::character::CharacterDefinition::legacy_human(preset.appearance()),
    });
    app.world_mut().spawn((
        PlayerFighter,
        crate::arena::staged_fighter_transform(-30.0),
        attributes,
        crate::character::FighterName(preset.name().into()),
        crate::spells::Mana::full(&attributes),
        caster.known,
        crate::character::Health {
            current: 90,
            max: 90,
        },
        crate::character::Stamina {
            current: 50,
            max: 50,
        },
    ));
    let attributes = crate::creation::HeroPreset::Voinicul.attributes();
    app.world_mut().spawn((
        EnemyFighter,
        crate::arena::staged_fighter_transform(110.0),
        attributes,
        crate::character::FighterName("Hoț de codru".into()),
        crate::spells::Mana::full(&attributes),
        crate::spells::KnownSpells::EMPTY,
        crate::character::Health {
            current: 70,
            max: 70,
        },
        crate::character::Stamina {
            current: 40,
            max: 40,
        },
    ));
    app.world_mut()
        .run_system_once(crate::combat::hud::spawn_hud)
        .unwrap();
    app.add_systems(
        Update,
        (
            update_action_buttons,
            crate::combat::hud::update_labels,
            crate::combat::hud::update_bar_fills,
        ),
    );
    app.add_systems(
        PostUpdate,
        desktop_fit::fit_desktop_banner
            .after(bevy::ui::UiSystems::Layout)
            .before(bevy::transform::TransformSystems::Propagate),
    );
    app
}

#[test]
fn shove_nine_row_design_floor_and_actual_production_bounds_probe() {
    assert_eq!(super::super::super::actions::ALL_ACTIONS.len(), 10);
    assert_eq!(banner_occupied_height(), 610.0);
    assert_eq!(BANNER_MAX_HEIGHT_PERCENT, 85.0, "no unapproved cap change");
    assert!(
        banner_occupied_height() > 600.0 * BANNER_MAX_HEIGHT_PERCENT / 100.0,
        "honest nine-row floor must expose the old600stage cap failure"
    );
    for (width, height) in [(800, 600), (1067, 800)] {
        let mut app = cpu_hud(width, height);
        let stage = Rect::from_corners(Vec2::ZERO, Vec2::new(width as f32, height as f32));
        let root = {
            let (node, transform) = app
                .world_mut()
                .query_filtered::<(&ComputedNode, &UiGlobalTransform), With<ActionBarRoot>>()
                .single(app.world())
                .unwrap();
            logical_node_rect(transform, node)
        };
        let panels: Vec<_> = app
            .world_mut()
            .query::<(&FighterPanelRoot, &ComputedNode, &UiGlobalTransform)>()
            .iter(app.world())
            .map(|(panel, node, transform)| (panel.0, logical_node_rect(transform, node)))
            .collect();
        let logs: Vec<_> = app
            .world_mut()
            .query_filtered::<(&ComputedNode, &UiGlobalTransform), With<LogPanelRoot>>()
            .iter(app.world())
            .map(|(node, transform)| logical_node_rect(transform, node))
            .collect();
        let rows: Vec<_> = app.world_mut().query::<(&ActionButton, &ComputedNode, &UiGlobalTransform, Has<Focusable>, Option<&CalculatedClip>)>()
            .iter(app.world()).map(|(button, node, transform, focus, clip)| {
                let rect = logical_node_rect(transform, node);
                let inside = |outer: Rect| outer.contains(rect.min) && outer.contains(rect.max);
                serde_json::json!({"id":button.id,"rect":[rect.min.x,rect.min.y,rect.width(),rect.height()],
                    "inside_stage":inside(stage),"inside_banner":inside(root),"focusable":focus,
                    "clip":clip.map(|c|format!("{:?}",c.clip)),
                    "status_overlap":panels.iter().any(|(_,p)|!p.intersect(rect).is_empty()),
                    "log_overlap":logs.iter().any(|p|!p.intersect(rect).is_empty())})
            }).collect();
        assert_eq!(rows.len(), 10);
        for row in &rows {
            assert_eq!(row["focusable"], true);
            assert!(row["rect"][2].as_f64().unwrap() >= 44.0);
            assert!(row["rect"][3].as_f64().unwrap() >= 44.0);
        }
        println!(
            "SHOVE_NATIVE_LAYOUT {}",
            serde_json::json!({
                "width":width,"height":height,"stage":format!("{stage:?}"),"banner":format!("{root:?}"),
                "nominal_required":610,"cap":height as f32 * 0.85,
                "panels":format!("{panels:?}"),"logs":format!("{logs:?}"),"rows":rows,
                "note":"actual CPU production HUD builders/live descriptor text/bundled font; not GPU pixels; images default handles"
            })
        );
    }
}

fn settle(app: &mut App) {
    for _ in 0..5 {
        app.update();
    }
}

fn tab(app: &mut App) {
    use bevy::input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    };
    for state in [ButtonState::Pressed, ButtonState::Released] {
        app.world_mut().write_message(KeyboardInput {
            key_code: KeyCode::Tab,
            logical_key: Key::Tab,
            state,
            text: None,
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    }
    settle(app);
}

fn contains(outer: Rect, inner: Rect) -> bool {
    inner.min.x >= outer.min.x - 0.1
        && inner.min.y >= outer.min.y - 0.1
        && inner.max.x <= outer.max.x + 0.1
        && inner.max.y <= outer.max.y + 0.1
}

#[test]
fn shove_scroll_all_nine_keyboard_targets_fit_live_safe_intervals_and_wheel() {
    use crate::ui_widgets::focus::InputFocus;
    let cases = [
        ("center", -30.0, 110.0, -30.0, 110.0),
        ("player_wall", -150.0, -10.0, -150.0, -10.0),
        ("enemy_wall", 190.0, 330.0, 190.0, 330.0),
        ("enemy_shove_tween", -140.0, 110.0, -30.0, 110.0),
        ("player_shove_tween", 80.0, 330.0, 80.0, 220.0),
        ("current_left_union", -40.0, 110.0, -150.0, 110.0),
    ];
    for (width, height) in [(800, 600), (1067, 800)] {
        for grown in [false, true] {
            for (name, player, enemy, current_player, current_enemy) in cases {
                let mut app = cpu_hud(width, height);
                *app.world_mut().resource_mut::<DuelPositions>() = DuelPositions {
                    player_x: player,
                    enemy_x: enemy,
                };
                assert!(enemy - player >= 140.0 && current_enemy - current_player >= 140.0);
                for (mut transform, is_player) in app.world_mut().query_filtered::<(&mut Transform, Has<PlayerFighter>), Or<(With<PlayerFighter>, With<EnemyFighter>)>>()
                    .iter_mut(app.world_mut()) {
                    transform.translation.x = if is_player { current_player } else { current_enemy };
                }
                if grown {
                    let mut effects = app.world_mut().resource_mut::<CombatEffects>();
                    effects
                        .0
                        .apply(
                            crate::combat::effects::GUARD,
                            CombatSide::Player,
                            CombatSide::Player,
                        )
                        .unwrap();
                    effects
                        .0
                        .apply(
                            crate::combat::effect_adapters::fixtures::FIGHT_DEBUFF,
                            CombatSide::Enemy,
                            CombatSide::Player,
                        )
                        .unwrap();
                }
                settle(&mut app);
                let stage = Rect::from_corners(Vec2::ZERO, Vec2::new(width as f32, height as f32));
                let (root, inner) = {
                    let mut query = app.world_mut().query::<(
                        &ComputedNode,
                        &UiGlobalTransform,
                        Has<ActionBarRoot>,
                        Has<desktop_fit::DesktopBannerViewport>,
                    )>();
                    let root = query
                        .iter(app.world())
                        .find(|(_, _, root, _)| *root)
                        .unwrap();
                    let inner = query
                        .iter(app.world())
                        .find(|(_, _, _, inner)| *inner)
                        .unwrap();
                    (
                        logical_node_rect(root.1, root.0),
                        logical_node_rect(inner.1, inner.0),
                    )
                };
                assert!(contains(stage, root), "{name}/{height}/{grown}: {root:?}");
                assert!(root.height() <= height as f32 * 0.85 + 0.1);
                assert!(
                    inner.height() >= 44.0,
                    "UNSUPPORTED geometry: {name}/{height}/{grown}: {inner:?}"
                );
                if height == 800 && name == "center" && !grown {
                    assert!((root.height() - 610.0).abs() < 0.1);
                    assert!((root.max.y - 784.0).abs() < 0.1);
                }
                let mut obstacles: Vec<_> = app
                    .world_mut()
                    .query::<(
                        &ComputedNode,
                        &UiGlobalTransform,
                        Has<FighterPanelRoot>,
                        Has<LogPanelRoot>,
                    )>()
                    .iter(app.world())
                    .filter(|(_, _, panel, log)| *panel || *log)
                    .map(|(n, t, _, _)| logical_node_rect(t, n))
                    .collect();
                let letterbox = *app.world().resource::<LetterboxRect>();
                for (rest, current) in [(player, current_player), (enemy, current_enemy)] {
                    let rect = |x| {
                        desktop_fit::readable_rect(
                            crate::arena::staged_fighter_transform(x)
                                .translation
                                .truncate(),
                            letterbox,
                        )
                    };
                    obstacles.push(rect(rest).union(rect(current)));
                }
                assert!(
                    obstacles.iter().all(|r| root.intersect(*r).is_empty()),
                    "{name}/{height}/{grown}: banner collision {root:?}/{obstacles:?}"
                );
                tab(&mut app); // Existing HUD pause button precedes the nine actions.
                let expected = [
                    "quick-strike",
                    "normal-strike",
                    "heavy-strike",
                    "step-forward",
                    "leap-forward",
                    "step-back",
                    "block",
                    "imbrancire",
                    "rest",
                    "batjocura",
                ];
                for id in expected {
                    tab(&mut app);
                    let focused = app.world().resource::<InputFocus>().get().unwrap();
                    assert_eq!(
                        app.world().get::<ActionButton>(focused).map(|b| b.id),
                        Some(id)
                    );
                    let node = app.world().get::<ComputedNode>(focused).unwrap();
                    let rect = logical_node_rect(
                        app.world().get::<UiGlobalTransform>(focused).unwrap(),
                        node,
                    );
                    assert!(rect.width() >= 44.0 && rect.height() >= 44.0);
                    assert!(
                        contains(inner, rect) && contains(stage, rect),
                        "{name}/{height}/{grown}/{id}: focused target clipped {rect:?}/{inner:?}"
                    );
                    let clip = app.world().get::<CalculatedClip>(focused).unwrap();
                    assert!(
                        contains(clip.clip, rect),
                        "actual CalculatedClip clips {id}: {:?}",
                        clip.clip
                    );
                    assert!(obstacles.iter().all(|r| rect.intersect(*r).is_empty()));
                }
                if height == 600 && name == "center" && !grown {
                    {
                        let mut effects = app.world_mut().resource_mut::<CombatEffects>();
                        effects
                            .0
                            .apply(
                                crate::combat::effects::GUARD,
                                CombatSide::Player,
                                CombatSide::Player,
                            )
                            .unwrap();
                        effects
                            .0
                            .apply(
                                crate::combat::effect_adapters::fixtures::FIGHT_DEBUFF,
                                CombatSide::Enemy,
                                CombatSide::Player,
                            )
                            .unwrap();
                    }
                    settle(&mut app);
                    let focused = app.world().resource::<InputFocus>().get().unwrap();
                    let node = app.world().get::<ComputedNode>(focused).unwrap();
                    let rect = logical_node_rect(
                        app.world().get::<UiGlobalTransform>(focused).unwrap(),
                        node,
                    );
                    let clip = app.world().get::<CalculatedClip>(focused).unwrap().clip;
                    assert!(
                        contains(clip, rect),
                        "live FX growth must re-run existing focus reveal: {rect:?}/{clip:?}"
                    );
                    println!(
                        "SHOVE_LIVE_FX_FOCUS_REVEAL focused=batjocura rect={rect:?} clip={clip:?}"
                    );
                }
                let before = app
                    .world_mut()
                    .query_filtered::<&ScrollPosition, With<desktop_fit::DesktopBannerViewport>>()
                    .single(app.world())
                    .unwrap()
                    .0
                    .y;
                app.world_mut()
                    .write_message(bevy::input::mouse::MouseWheel {
                        unit: bevy::input::mouse::MouseScrollUnit::Pixel,
                        phase: bevy::input::touch::TouchPhase::Moved,
                        x: 0.0,
                        y: 30.0,
                        window: Entity::PLACEHOLDER,
                    });
                settle(&mut app);
                let after = app
                    .world_mut()
                    .query_filtered::<&ScrollPosition, With<desktop_fit::DesktopBannerViewport>>()
                    .single(app.world())
                    .unwrap()
                    .0
                    .y;
                if before > 1.0 {
                    assert!(
                        after < before,
                        "wheel must not fight focus reveal: {before} -> {after}"
                    );
                }
                println!(
                    "SHOVE_SCROLL_CONTRACT name={name} height={height} grown={grown} banner={root:?} true_clip={inner:?} wheel={before}->{after} all10_keyboard_visible=true"
                );
            }
        }
    }
}
