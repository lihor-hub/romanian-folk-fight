use super::*;

#[test]
fn spells_phone_pointer_invalid_start_hidden_despawn_and_association_loss() {
    let mut app = fixture(true);
    let (root, viewport, group) = log(&mut app);
    let original = rect(&app, root);
    let bottom = position(&app, viewport);
    let (outer, inner) = nested(&mut app);
    // A real banner hit is a blocking non-scroll start, not a delayed capture.
    touch(&mut app, 11, TouchPhase::Started, Vec2::new(195., 100.));
    assert!(hit(&mut app, PointerId::Touch(11)).is_some());
    touch(&mut app, 11, TouchPhase::Moved, Vec2::new(150., 345.));
    assert_eq!(position(&app, inner), 0.);
    assert_eq!(position(&app, outer), 0.);
    assert_eq!(position(&app, viewport), bottom);
    touch(&mut app, 11, TouchPhase::Ended, Vec2::new(150., 345.));

    touch(&mut app, 12, TouchPhase::Started, Vec2::new(150., 345.));
    let actual = hit(&mut app, PointerId::Touch(12)).unwrap();
    assert!(ancestor(&app, actual, inner));
    touch(&mut app, 12, TouchPhase::Moved, Vec2::new(150., 351.));
    assert_eq!(position(&app, inner), 6.);
    app.world_mut().get_mut::<Node>(outer).unwrap().display = Display::None;
    app.update(); // owner hidden through ancestor; cancellation WITHOUT Move
    assert_eq!(
        app.world()
            .resource::<crate::ui_widgets::ScrollCapture>()
            .captured_owner(),
        None
    );
    app.world_mut().get_mut::<Node>(outer).unwrap().display = Display::Flex;
    for _ in 0..3 {
        app.update();
    }
    let settled = position(&app, inner);
    touch(&mut app, 12, TouchPhase::Moved, Vec2::new(150., 357.));
    assert_eq!(
        position(&app, inner),
        settled,
        "no resume after hidden ancestor returns"
    );
    touch(&mut app, 12, TouchPhase::Ended, Vec2::new(150., 357.));

    touch(&mut app, 13, TouchPhase::Started, Vec2::new(150., 345.));
    let actual = hit(&mut app, PointerId::Touch(13)).unwrap();
    assert!(ancestor(&app, actual, inner));
    app.world_mut().despawn(inner);
    app.update(); // captured owner despawn; no Move needed
    assert_eq!(
        app.world()
            .resource::<crate::ui_widgets::ScrollCapture>()
            .captured_owner(),
        None
    );
    let saved_outer = position(&app, outer);
    touch(&mut app, 13, TouchPhase::Moved, Vec2::new(150., 351.));
    assert_eq!(
        position(&app, outer),
        saved_outer,
        "old gesture cannot retarget to surviving ancestor"
    );
    assert_eq!(position(&app, viewport), bottom);
    touch(&mut app, 13, TouchPhase::Ended, Vec2::new(150., 351.));

    wheel(&mut app, Vec2::new(195., 180.), 12., MouseScrollUnit::Pixel);
    let association_saved = position(&app, viewport);
    assert_eq!(association_saved, bottom - 12.);
    touch(&mut app, 14, TouchPhase::Started, Vec2::new(195., 220.));
    let actual = hit(&mut app, PointerId::Touch(14)).unwrap();
    assert!(ancestor(&app, actual, viewport));
    app.world_mut()
        .entity_mut(root)
        .remove::<crate::ui_widgets::ScrollTarget>();
    app.update(); // generic association loss, with zero gesture delta
    assert_eq!(
        app.world()
            .resource::<crate::ui_widgets::ScrollCapture>()
            .captured_owner(),
        None
    );
    app.world_mut()
        .entity_mut(root)
        .insert(crate::ui_widgets::ScrollTarget(viewport));
    app.update();
    touch(&mut app, 14, TouchPhase::Moved, Vec2::new(195., 226.));
    assert_eq!(
        position(&app, viewport),
        association_saved,
        "restored opt-in cannot revive old capture"
    );
    touch(&mut app, 14, TouchPhase::Canceled, Vec2::new(195., 226.));
    assert_inert(&app, root, group, original);
}

#[test]
fn spells_phone_pointer_wrong_window_and_destroyed_window_do_not_capture() {
    let mut app = fixture(true);
    let (_, viewport, _) = log(&mut app);
    wheel(&mut app, Vec2::new(195., 180.), 12., MouseScrollUnit::Pixel);
    let saved = position(&app, viewport);
    let other = app
        .world_mut()
        .spawn(Window {
            resolution: bevy::window::WindowResolution::new(390, 844),
            ..default()
        })
        .id();
    input(
        &mut app,
        MouseWheel {
            window: other,
            unit: MouseScrollUnit::Pixel,
            x: 0.,
            y: 12.,
            phase: TouchPhase::Moved,
        },
    );
    app.update();
    assert_eq!(
        position(&app, viewport),
        saved,
        "real but mismatched window has no owner"
    );
    touch(&mut app, 16, TouchPhase::Started, Vec2::new(195., 220.));
    let actual = hit(&mut app, PointerId::Touch(16)).unwrap();
    assert!(ancestor(&app, actual, viewport));
    let old_window = window(&mut app);
    app.world_mut().despawn(old_window);
    app.update(); // captured window disappears with NO touch Move
    assert_eq!(
        app.world()
            .resource::<crate::ui_widgets::ScrollCapture>()
            .captured_owner(),
        None
    );
    // Replace the real primary window from construction, not camera fields.
    // The original sole camera retains its original WindowRef::Primary target.
    let replacement = app
        .world_mut()
        .spawn((
            Window {
                resolution: bevy::window::WindowResolution::new(390, 844),
                ..default()
            },
            bevy::window::PrimaryWindow,
        ))
        .id();
    input(
        &mut app,
        bevy::window::WindowCreated {
            window: replacement,
        },
    );
    for _ in 0..3 {
        app.update();
    }
    let settled = position(&app, viewport);
    touch(&mut app, 16, TouchPhase::Moved, Vec2::new(195., 226.));
    assert_eq!(
        position(&app, viewport),
        settled,
        "old gesture cannot retarget to replacement window"
    );
    touch(&mut app, 16, TouchPhase::Ended, Vec2::new(195., 226.));
}
