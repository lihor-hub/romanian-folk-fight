//! Dynamic same-entity resize regression; unsupported tiny sizes are NOT made usable.
use super::*;

pub(super) fn resize_desktop(app: &mut App, height: f32) {
    // Feed the existing headless camera/UI pipeline new external geometry.
    // Desktop width never crosses the breakpoint; use the production 4:3
    // letterbox calculation (including horizontal bars), not banner geometry.
    let width = 1067.0;
    let stage_width = height * crate::core::LOGICAL_WIDTH / crate::core::LOGICAL_HEIGHT;
    *app.world_mut().resource_mut::<ViewportInfo>() = ViewportInfo {
        width,
        height,
        is_mobile: false,
    };
    *app.world_mut().resource_mut::<LetterboxRect>() = LetterboxRect {
        position: Vec2::new((width - stage_width) / 2.0, 0.0),
        size: Vec2::new(stage_width, height),
    };
    // A physical render target cannot be subpixel/empty. Logical stage zero
    // still exercises the fitter's zero geometry without a GPU surface.
    let world = app.world_mut();
    *world
        .query::<&mut bevy::camera::RenderTarget>()
        .single_mut(world)
        .unwrap() = bevy::camera::RenderTarget::None {
        size: UVec2::new(width as u32, height.ceil().max(1.0) as u32),
    };
    settle(app);
    settle(app);
}

fn action_entities(app: &mut App) -> Vec<Entity> {
    let mut entities: Vec<_> = app
        .world_mut()
        .query_filtered::<Entity, With<ActionButton>>()
        .iter(app.world())
        .collect();
    entities.sort();
    entities
}

#[test]
fn shove_desktop_collapse_then_grow_recovers_same_entities_and_focus() {
    let mut app = cpu_hud(1067, 800);
    // Include the actual same-breakpoint rebuild decision and root resizing;
    // there is no respawn/reset, synthetic positive inner size or new driver.
    app.init_resource::<PhonePaletteState>();
    app.add_systems(
        Update,
        (
            crate::combat::hud::apply_letterbox_to_hud_root,
            rebuild_action_bar_on_breakpoint_change,
        ),
    );
    settle(&mut app);
    let root_entity = app
        .world_mut()
        .query_filtered::<Entity, With<ActionBarRoot>>()
        .single(app.world())
        .unwrap();
    let inner_entity = app
        .world_mut()
        .query_filtered::<Entity, With<desktop_fit::DesktopBannerViewport>>()
        .single(app.world())
        .unwrap();
    let actions = action_entities(&mut app);
    assert_eq!(actions.len(), 10);
    tab(&mut app); // pause
    for _ in 0..9 {
        tab(&mut app);
    }
    let rest = app.world().resource::<InputFocus>().get().unwrap();
    assert_eq!(app.world().get::<ActionButton>(rest).unwrap().id, "rest");

    // Final400→600 leg has a positive but <44px inner interval: assert
    // recovery, not the impossible usability of a44px row while undersized.
    for (tiny, supported, collapsed) in [
        (16.0, 800.0, true),
        (0.5, 600.0, true),
        (0.0, 800.0, true),
        (400.0, 600.0, false),
    ] {
        resize_desktop(&mut app, tiny);
        let inner = app
            .world()
            .get::<ComputedNode>(inner_entity)
            .unwrap()
            .size();
        let cap = app.world().get::<Node>(root_entity).unwrap().max_height;
        if collapsed {
            assert_eq!(inner.y, 0.0, "must execute a real collapsed inner viewport");
            assert_eq!(
                cap,
                Val::Px(0.0),
                "unsupported interval is not hidden/clamped to1"
            );
        } else {
            assert!(
                inner.y > 0.0 && inner.y < 44.0,
                "must exercise positive undersized viewport: {inner:?}"
            );
            assert!(matches!(cap, Val::Px(value) if value > 0.0));
        }
        for (node, transform) in app
            .world_mut()
            .query::<(&ComputedNode, &UiGlobalTransform)>()
            .iter(app.world())
        {
            let rect = logical_node_rect(transform, node);
            assert!(rect.min.is_finite() && rect.max.is_finite());
            assert!(node.size().min_element() >= 0.0);
        }
        println!(
            "SHOVE_RESIZE_COLLAPSED logical_height={tiny} inner={inner:?} cap={cap:?} same_desktop=true"
        );
        assert_eq!(app.world().resource::<InputFocus>().get(), Some(rest));
        assert_eq!(action_entities(&mut app), actions);

        resize_desktop(&mut app, supported);
        assert_eq!(app.world().resource::<InputFocus>().get(), Some(rest));
        assert_eq!(action_entities(&mut app), actions);
        assert!(app.world().get::<ActionBarRoot>(root_entity).is_some());
        let inner = app
            .world()
            .get::<ComputedNode>(inner_entity)
            .unwrap()
            .size();
        assert!(
            inner.y >= 44.0,
            "grow must recover from prior zero viewport: {inner:?}"
        );
        let letterbox = *app.world().resource::<LetterboxRect>();
        let stage = Rect::from_corners(letterbox.position, letterbox.position + letterbox.size);
        let root = logical_node_rect(
            app.world().get::<UiGlobalTransform>(root_entity).unwrap(),
            app.world().get::<ComputedNode>(root_entity).unwrap(),
        );
        assert!(contains(stage, root));
        assert!(root.height() <= supported * 0.85 + 0.1);
        if supported == 800.0 {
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
        let positions = *app.world().resource::<DuelPositions>();
        for (transform, player) in app.world_mut()
            .query_filtered::<(&Transform, Has<PlayerFighter>), Or<(With<PlayerFighter>, With<EnemyFighter>)>>()
            .iter(app.world()) {
            let side = if player { CombatSide::Player } else { CombatSide::Enemy };
            let authoritative = crate::arena::staged_fighter_transform(positions.x_of(side));
            obstacles.push(desktop_fit::readable_rect(transform.translation.truncate(), letterbox)
                .union(desktop_fit::readable_rect(authoritative.translation.truncate(), letterbox)));
        }
        assert!(obstacles.iter().all(|r| root.intersect(*r).is_empty()));
        // Recovery must re-reveal the SAME Rest focus before any new Tab input.
        let rest_rect = logical_node_rect(
            app.world().get::<UiGlobalTransform>(rest).unwrap(),
            app.world().get::<ComputedNode>(rest).unwrap(),
        );
        assert!(contains(
            app.world().get::<CalculatedClip>(rest).unwrap().clip,
            rest_rect
        ));
        tab(&mut app); // newly registered Special action follows Rest
        let taunt = app.world().resource::<InputFocus>().get().unwrap();
        assert_eq!(
            app.world().get::<ActionButton>(taunt).unwrap().id,
            "batjocura"
        );
        let taunt_rect = logical_node_rect(
            app.world().get::<UiGlobalTransform>(taunt).unwrap(),
            app.world().get::<ComputedNode>(taunt).unwrap(),
        );
        assert!(taunt_rect.width() >= 44.0 && taunt_rect.height() >= 44.0);
        assert!(contains(stage, taunt_rect));
        assert!(contains(
            app.world().get::<CalculatedClip>(taunt).unwrap().clip,
            taunt_rect
        ));
        assert!(
            obstacles
                .iter()
                .all(|r| taunt_rect.intersect(*r).is_empty())
        );
        tab(&mut app); // pause, after Batjocură wraps
        for id in [
            "quick-strike",
            "normal-strike",
            "heavy-strike",
            "step-forward",
            "leap-forward",
            "step-back",
            "block",
            "imbrancire",
            "rest",
        ] {
            tab(&mut app);
            let focused = app.world().resource::<InputFocus>().get().unwrap();
            assert_eq!(app.world().get::<ActionButton>(focused).unwrap().id, id);
            let node = app.world().get::<ComputedNode>(focused).unwrap();
            let rect =
                logical_node_rect(app.world().get::<UiGlobalTransform>(focused).unwrap(), node);
            assert!(rect.width() >= 44.0 && rect.height() >= 44.0);
            assert!(contains(stage, rect));
            let clip = app.world().get::<CalculatedClip>(focused).unwrap().clip;
            let raw = app.world().get::<ScrollPosition>(inner_entity).unwrap().0;
            let computed = app.world().get::<ComputedNode>(inner_entity).unwrap();
            println!(
                "SHOVE_RESIZE_FOCUS tiny={tiny} height={supported} id={id} rect={rect:?} clip={clip:?} raw={raw:?} resolved_physical={:?}",
                computed.scroll_position
            );
            assert!(contains(clip, rect));
            let resolved = computed.scroll_position * computed.inverse_scale_factor();
            assert!(
                (raw - resolved).abs().max_element() < 0.1,
                "focused raw/resolved mismatch: {raw:?}/{resolved:?}"
            );
            assert!(obstacles.iter().all(|r| rect.intersect(*r).is_empty()));
        }
        println!(
            "SHOVE_RESIZE_RECOVERED tiny={tiny} height={supported} root={root:?} inner={inner:?} same_entities=true same_focus_rest=true all10_trueclip_44px=true"
        );
        if supported == 600.0 {
            let before = app.world().get::<ScrollPosition>(inner_entity).unwrap().0;
            assert!(
                before.y > 30.0,
                "Rest must be scrolled into view before wheel proof"
            );
            app.world_mut()
                .write_message(bevy::input::mouse::MouseWheel {
                    unit: bevy::input::mouse::MouseScrollUnit::Pixel,
                    phase: bevy::input::touch::TouchPhase::Moved,
                    x: 0.0,
                    y: 30.0,
                    window: Entity::PLACEHOLDER,
                });
            settle(&mut app);
            let user_offset = app.world().get::<ScrollPosition>(inner_entity).unwrap().0;
            assert!(
                user_offset.y < before.y,
                "normal wheel after recovery must work"
            );
            settle(&mut app);
            settle(&mut app);
            assert_eq!(
                app.world().get::<ScrollPosition>(inner_entity).unwrap().0,
                user_offset,
                "stable geometry must not rewind wheel or re-reveal Rest"
            );
            let computed = app.world().get::<ComputedNode>(inner_entity).unwrap();
            let resolved = computed.scroll_position * computed.inverse_scale_factor();
            assert!((user_offset - resolved).abs().max_element() < 0.1);
            assert_eq!(app.world().resource::<InputFocus>().get(), Some(rest));
            println!(
                "SHOVE_RESIZE_WHEEL tiny={tiny} before={before:?} user_offset={user_offset:?} resolved={resolved:?} stable_frames=10 same_rest_focus=true no_snap=true"
            );
        }
    }
}
