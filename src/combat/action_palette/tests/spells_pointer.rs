//! Native-window routing proofs; production picking, never synthesized hits.
#[path = "spells_pointer_lifecycle.rs"]
mod lifecycle;
#[path = "spells_reader.rs"]
mod reader;
use super::*;
use bevy::input::{
    mouse::{MouseScrollUnit, MouseWheel},
    touch::{TouchInput, TouchPhase},
};
use bevy::picking::{
    hover::HoverMap,
    pointer::{PointerId, PointerInteraction},
};

fn window(app: &mut App) -> Entity {
    app.world_mut()
        .query_filtered::<Entity, With<bevy::window::PrimaryWindow>>()
        .single(app.world())
        .unwrap()
}
fn input<M: Message + Clone + Into<bevy::window::WindowEvent>>(app: &mut App, message: M) {
    app.world_mut().write_message(message.clone().into());
    app.world_mut().write_message(message);
}
fn wheel(app: &mut App, point: Vec2, y: f32, unit: MouseScrollUnit) {
    let window = window(app);
    input(
        app,
        bevy::window::CursorMoved {
            window,
            position: point,
            delta: None,
        },
    );
    input(
        app,
        MouseWheel {
            window,
            unit,
            x: 0.,
            y,
            phase: TouchPhase::Moved,
        },
    );
    app.update();
}
fn touch(app: &mut App, id: u64, phase: TouchPhase, position: Vec2) {
    let window = window(app);
    input(
        app,
        TouchInput {
            window,
            id,
            phase,
            position,
            force: None,
        },
    );
    app.update();
}
pub(super) fn key(app: &mut App, code: KeyCode) {
    use bevy::input::{
        ButtonState,
        keyboard::{Key, KeyboardInput},
    };
    let window = window(app);
    let logical_key = match code {
        KeyCode::Tab => Key::Tab,
        KeyCode::Escape => Key::Escape,
        KeyCode::Enter => Key::Enter,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::Space => Key::Space,
        KeyCode::ArrowUp => Key::ArrowUp,
        KeyCode::ArrowDown => Key::ArrowDown,
        KeyCode::ArrowLeft => Key::ArrowLeft,
        KeyCode::ArrowRight => Key::ArrowRight,
        KeyCode::Digit1 => Key::Character("1".into()),
        _ => panic!("unsupported test key"),
    };
    for state in [ButtonState::Pressed, ButtonState::Released] {
        input(
            app,
            KeyboardInput {
                window,
                key_code: code,
                logical_key: logical_key.clone(),
                state,
                text: None,
                repeat: false,
            },
        );
        app.update();
    }
    app.update();
}
fn fixture(grown: bool) -> App {
    fixture_scaled(grown, 1.)
}
fn fixture_scaled(grown: bool, scale: f32) -> App {
    let mut app = fresh_phone_probe_scaled(390, grown, true, true, scale);
    app.init_resource::<crate::audio::AudioSettings>()
        .insert_resource(crate::settings::SettingsStore::with_backend(
            crate::save::MemoryBackend(std::sync::Arc::new(std::sync::Mutex::new(None))),
        ))
        .add_message::<crate::flow::FlowIntent>()
        .add_plugins((
            crate::settings::SettingsPlugin,
            crate::combat::pause::PausePlugin,
        ));
    app.world_mut()
        .run_system_once(stage_probe_rendered_fighters)
        .unwrap();
    crate::announcer::stage_banner_for_layout_probe(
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
    let camera = app
        .world_mut()
        .query_filtered::<Entity, With<Camera>>()
        .single(app.world())
        .unwrap();
    let nodes: Vec<_> = app
        .world_mut()
        .query::<(
            Entity,
            &ComputedNode,
            &ComputedUiTargetCamera,
            &ComputedUiRenderTargetInfo,
        )>()
        .iter(app.world())
        .filter(|(_, node, ..)| node.size().min_element() > 0.)
        .map(|(entity, _, target, info)| (entity, target.get(), info.physical_size()))
        .collect();
    assert!(!nodes.is_empty());
    for (entity, target, size) in nodes {
        assert_eq!(target, Some(camera), "real target identity {entity}");
        assert_eq!(
            size,
            UVec2::new(
                (390_f32 * scale).round() as u32,
                (844_f32 * scale).round() as u32
            ),
            "real positive dimensions {entity}"
        );
    }
    app
}
fn position(app: &App, entity: Entity) -> f32 {
    app.world().get::<ScrollPosition>(entity).unwrap().0.y
}
fn log(app: &mut App) -> (Entity, Entity, Entity) {
    let (root, inner, group) = app
        .world_mut()
        .query::<(Entity, &crate::combat::hud::BoundedPhoneLog)>()
        .single(app.world())
        .map(|(root, state)| (root, state.viewport, state.focus_group))
        .unwrap();
    (root, inner, group)
}
fn ancestor(app: &App, mut child: Entity, parent: Entity) -> bool {
    loop {
        if child == parent {
            return true;
        }
        let Some(link) = app.world().get::<ChildOf>(child) else {
            return false;
        };
        child = link.parent();
    }
}
fn hit(app: &mut App, id: PointerId) -> Option<Entity> {
    let hit = app
        .world_mut()
        .query::<(&PointerId, &PointerInteraction)>()
        .iter(app.world())
        .find(|(pointer, _)| **pointer == id)
        .and_then(|(_, interaction)| interaction.get_nearest_hit().map(|(entity, _)| *entity));
    if let Some(hit) = hit {
        assert!(
            app.world()
                .resource::<HoverMap>()
                .0
                .get(&id)
                .unwrap()
                .contains_key(&hit)
        );
    }
    hit
}
fn assert_inert(app: &App, root: Entity, group: Entity, original: Rect) {
    assert_eq!(rect(app, root), original);
    assert_eq!(
        app.world().get::<ScrollPosition>(group).unwrap().0,
        Vec2::ZERO
    );
    let hud = app.world().get::<ChildOf>(group).unwrap().parent();
    assert_eq!(
        app.world().get::<ScrollPosition>(hud).unwrap().0,
        Vec2::ZERO
    );
}

/// An ordinary nested scroll hierarchy, built once per test, not an input wrapper.
fn nested(app: &mut App) -> (Entity, Entity) {
    let outer = app
        .world_mut()
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(100.),
                top: Val::Px(300.),
                width: Val::Px(160.),
                height: Val::Px(120.),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            GlobalZIndex(100),
            crate::ui_widgets::Scrollable,
        ))
        .id();
    let content = app
        .world_mut()
        .spawn(Node {
            width: Val::Px(160.),
            height: Val::Px(400.),
            flex_shrink: 0.,
            ..default()
        })
        .id();
    let inner = app
        .world_mut()
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(20.),
                top: Val::Px(20.),
                width: Val::Px(100.),
                height: Val::Px(50.),
                overflow: Overflow::scroll_y(),
                ..default()
            },
            crate::ui_widgets::Scrollable,
        ))
        .id();
    let text_font = app.world().resource::<crate::core::UiFont>().text_font(15.);
    let text = app
        .world_mut()
        .spawn((
            Text::new("Încercare\n".repeat(30)),
            text_font,
            Node {
                flex_shrink: 0.,
                ..default()
            },
        ))
        .id();
    app.world_mut().entity_mut(inner).add_child(text);
    app.world_mut().entity_mut(content).add_child(inner);
    app.world_mut().entity_mut(outer).add_child(content);
    for _ in 0..3 {
        app.update();
    }
    (outer, inner)
}

#[test]
fn spells_phone_pointer_reverse_nested_clip_blocking_and_wheel_units() {
    let mut app = fixture(true);
    let (root, viewport, group) = log(&mut app);
    let original = rect(&app, root);
    let bottom = position(&app, viewport);
    let other_before: Vec<_> = app
        .world_mut()
        .query_filtered::<(Entity, &ScrollPosition), With<crate::ui_widgets::Scrollable>>()
        .iter(app.world())
        .filter(|(entity, _)| *entity != viewport)
        .map(|(entity, scroll)| (entity, scroll.0))
        .collect();
    // Padding hits the original associated outer region, not the inner clip.
    wheel(&mut app, Vec2::new(195., 180.), 24., MouseScrollUnit::Pixel);
    assert_eq!(hit(&mut app, PointerId::Mouse), Some(root));
    assert_eq!(position(&app, viewport), bottom - 24.);
    for (entity, before) in other_before {
        assert_eq!(app.world().get::<ScrollPosition>(entity).unwrap().0, before);
    }
    wheel(&mut app, Vec2::new(195., 220.), 1., MouseScrollUnit::Line);
    let target = hit(&mut app, PointerId::Mouse).unwrap();
    assert!(ancestor(&app, target, viewport));
    // Existing helper unit magnitude retained; exactly one delta, no double driver.
    assert_eq!(position(&app, viewport), bottom - 25.);
    let saved = position(&app, viewport);
    wheel(&mut app, Vec2::new(388., 840.), 24., MouseScrollUnit::Pixel);
    assert_eq!(position(&app, viewport), saved);
    let (outer, inner) = nested(&mut app);
    let point = Vec2::new(150., 345.);
    wheel(&mut app, point, -12., MouseScrollUnit::Pixel);
    let actual = hit(&mut app, PointerId::Mouse).unwrap();
    assert!(ancestor(&app, actual, inner));
    assert_eq!(position(&app, inner), 12.);
    assert_eq!(position(&app, outer), 0.);
    assert_eq!(position(&app, viewport), saved);
    // Text extends below its true inner clip; it cannot receive this hit.
    wheel(
        &mut app,
        Vec2::new(150., 390.),
        -12.,
        MouseScrollUnit::Pixel,
    );
    let actual = hit(&mut app, PointerId::Mouse).unwrap();
    assert!(ancestor(&app, actual, outer) && !ancestor(&app, actual, inner));
    assert_eq!(position(&app, outer), 12.);
    assert_eq!(position(&app, inner), 12.);
    let blocker = app
        .world_mut()
        .spawn((
            Node {
                position_type: PositionType::Absolute,
                left: Val::Px(100.),
                top: Val::Px(300.),
                width: Val::Px(160.),
                height: Val::Px(120.),
                ..default()
            },
            GlobalZIndex(200),
            BackgroundColor(Color::BLACK),
        ))
        .id();
    for _ in 0..3 {
        app.update();
    }
    wheel(&mut app, point, -12., MouseScrollUnit::Pixel);
    assert_eq!(hit(&mut app, PointerId::Mouse), Some(blocker));
    assert_eq!(position(&app, outer), 12.);
    assert_eq!(position(&app, inner), 12.);
    assert_eq!(position(&app, viewport), saved);
    assert_inert(&app, root, group, original);
}

#[test]
fn spells_phone_pointer_touch_capture_outback_multifinger_and_real_context_switch() {
    let mut app = fixture(true);
    let (root, viewport, group) = log(&mut app);
    let original = rect(&app, root);
    let bottom = position(&app, viewport);
    touch(&mut app, 7, TouchPhase::Started, Vec2::new(195., 220.));
    let actual = hit(&mut app, PointerId::Touch(7)).unwrap();
    assert!(ancestor(&app, actual, viewport));
    touch(&mut app, 7, TouchPhase::Moved, Vec2::new(195., 208.));
    assert_eq!(position(&app, viewport), bottom - 12.);
    touch(&mut app, 7, TouchPhase::Moved, Vec2::new(5., 208.));
    touch(&mut app, 7, TouchPhase::Moved, Vec2::new(5., 196.));
    assert_eq!(position(&app, viewport), bottom - 24.);
    touch(&mut app, 7, TouchPhase::Moved, Vec2::new(195., 208.));
    assert_eq!(position(&app, viewport), bottom - 12.);
    touch(&mut app, 8, TouchPhase::Started, Vec2::new(195., 602.));
    touch(&mut app, 8, TouchPhase::Moved, Vec2::new(195., 590.));
    assert_eq!(position(&app, viewport), bottom - 12.);
    touch(&mut app, 7, TouchPhase::Ended, Vec2::new(195., 208.));
    touch(&mut app, 8, TouchPhase::Moved, Vec2::new(195., 578.));
    assert_eq!(position(&app, viewport), bottom - 12.);
    touch(&mut app, 8, TouchPhase::Ended, Vec2::new(195., 578.));
    // Real Escape/Tab/Enter opens the production pause then Settings, without
    // inserting UI context flags or forging focus/Interaction.
    touch(&mut app, 9, TouchPhase::Started, Vec2::new(195., 220.));
    key(&mut app, KeyCode::Escape);
    assert_eq!(
        *app.world()
            .resource::<State<crate::combat::pause::PauseState>>()
            .get(),
        crate::combat::pause::PauseState::Paused
    );
    key(&mut app, KeyCode::Tab);
    key(&mut app, KeyCode::Enter);
    assert!(
        app.world()
            .contains_resource::<crate::settings::SettingsOpen>()
    );
    touch(&mut app, 9, TouchPhase::Moved, Vec2::new(195., 208.));
    assert_eq!(position(&app, viewport), bottom - 12.);
    key(&mut app, KeyCode::Escape);
    assert!(
        !app.world()
            .contains_resource::<crate::settings::SettingsOpen>()
    );
    key(&mut app, KeyCode::Escape);
    assert_eq!(
        *app.world()
            .resource::<State<crate::combat::pause::PauseState>>()
            .get(),
        crate::combat::pause::PauseState::Running
    );
    touch(&mut app, 9, TouchPhase::Moved, Vec2::new(195., 196.));
    assert_eq!(
        position(&app, viewport),
        bottom - 12.,
        "old gesture never resumes when Settings closes"
    );
    touch(&mut app, 9, TouchPhase::Ended, Vec2::new(195., 196.));
    touch(&mut app, 10, TouchPhase::Started, Vec2::new(195., 220.));
    touch(&mut app, 10, TouchPhase::Moved, Vec2::new(195., 214.));
    assert_eq!(position(&app, viewport), bottom - 18.);
    let window = window(&mut app);
    input(
        &mut app,
        bevy::window::WindowFocused {
            window,
            focused: false,
        },
    );
    app.update(); // cancellation with NO touch Move
    input(
        &mut app,
        bevy::window::WindowFocused {
            window,
            focused: true,
        },
    );
    app.update();
    touch(&mut app, 10, TouchPhase::Moved, Vec2::new(195., 208.));
    assert_eq!(position(&app, viewport), bottom - 18.);
    touch(&mut app, 10, TouchPhase::Canceled, Vec2::new(195., 208.));
    assert_inert(&app, root, group, original);
}

#[test]
fn spells_phone_pointer_legacy_no_association_keeps_broadcast() {
    let mut app = fixture(false);
    // Generic opt-out only: this tests the helper's exact legacy path, not a
    // caster/noncaster hierarchy or raster-restoration claim.
    let (root, _, _) = log(&mut app);
    app.world_mut()
        .entity_mut(root)
        .remove::<crate::ui_widgets::ScrollTarget>();
    app.update();
    assert_eq!(
        app.world_mut()
            .query::<&crate::ui_widgets::ScrollTarget>()
            .iter(app.world())
            .count(),
        0
    );
    let (outer, inner) = nested(&mut app);
    // No mouse location required by the unchanged legacy path.
    let window = window(&mut app);
    input(
        &mut app,
        MouseWheel {
            window,
            unit: MouseScrollUnit::Pixel,
            x: 0.,
            y: -12.,
            phase: TouchPhase::Moved,
        },
    );
    app.update();
    assert_eq!(position(&app, outer), 12.);
    assert_eq!(position(&app, inner), 12.);
    for (id, y) in [(70, 345.), (71, 350.)] {
        touch(&mut app, id, TouchPhase::Started, Vec2::new(150., y));
    }
    for (id, y) in [(70, 351.), (71, 356.)] {
        input(
            &mut app,
            TouchInput {
                window,
                id,
                phase: TouchPhase::Moved,
                position: Vec2::new(150., y),
                force: None,
            },
        );
    }
    app.update();
    assert_eq!(position(&app, outer), 24., "legacy still sums both fingers");
    assert_eq!(position(&app, inner), 24.);
}
