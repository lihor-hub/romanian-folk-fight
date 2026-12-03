use super::*;

fn observe(app: &App, text: Entity, seen: &mut [bool], lines_seen: &mut [bool]) {
    let node = app.world().get::<ComputedNode>(text).unwrap();
    let origin = app
        .world()
        .get::<UiGlobalTransform>(text)
        .unwrap()
        .translation
        - node.size() / 2.;
    let clip = app
        .world()
        .get::<CalculatedClip>(text)
        .expect("actual engine clip")
        .clip;
    let layout = app.world().get::<bevy::text::TextLayoutInfo>(text).unwrap();
    let mut unions = vec![None::<Rect>; lines_seen.len()];
    for (index, glyph) in layout.glyphs.iter().enumerate() {
        let ink = Rect::from_center_size(origin + glyph.position, glyph.atlas_info.rect.size());
        if ink.width() > 0. && ink.height() > 0. {
            unions[glyph.line_index] =
                Some(unions[glyph.line_index].map_or(ink, |row| row.union(ink)));
        }
        if ink.width() == 0.
            || ink.height() == 0.
            || (clip.min.cmple(ink.min).all() && clip.max.cmpge(ink.max).all())
        {
            seen[index] = true;
        }
    }
    // Approved whole-visible-line proof: the full actual ink UNION for
    // each line fits in ONE view, not glyphs collected across different views.
    // Unpainted typographic leading is not a visible readability obligation.
    for (index, union) in unions.into_iter().enumerate() {
        if union.is_none_or(|row| clip.min.cmple(row.min).all() && clip.max.cmpge(row.max).all()) {
            lines_seen[index] = true;
        }
    }
}

#[test]
fn spells_phone_reader_all_raw_unicode_clusters_lines_and_glyphs_reached_by_real_inputs() {
    for scale in [1., 1.25] {
        for width in [320, 390, 430] {
            for effects in [false, true] {
                for populated in [false, true] {
                    let mut app = fresh_phone_probe_scaled(width, effects, populated, true, scale);
                    app.world()
                        .resource::<bevy::a11y::AccessibilityRequested>()
                        .set(true);
                    if populated {
                        let originals: Vec<_> = app
                            .world()
                            .resource::<crate::combat::hud::CombatLog>()
                            .lines()
                            .map(str::to_owned)
                            .collect();
                        for original in originals {
                            app.world_mut()
                                .resource_mut::<crate::combat::hud::CombatLog>()
                                .push(format!("{original}\nȘțâăî, ffi, e\u{301} — sfârșit."));
                        }
                    }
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
                    let (root, viewport, _) = log(&mut app);
                    key(&mut app, KeyCode::Tab);
                    let (text, source) = log_text(&app, root);
                    let a11y = app
                        .world()
                        .get::<bevy::a11y::AccessibilityNode>(root)
                        .unwrap();
                    assert_eq!(a11y.role(), accesskit::Role::Log);
                    assert_eq!(a11y.label(), Some("Jurnalul luptei"));
                    assert!(a11y.description().unwrap().contains("PageUp"));
                    assert!(a11y.is_read_only());
                    assert!(app.world().get::<Button>(root).is_none());
                    let accessible_content = app
                        .world()
                        .get::<bevy::a11y::AccessibilityNode>(text)
                        .expect("real Bevy UI accessibility pipeline requested");
                    assert_eq!(accessible_content.role(), accesskit::Role::Label);
                    assert_eq!(accessible_content.value(), Some(source.as_str()));
                    let block = app
                        .world()
                        .get::<bevy::text::ComputedTextBlock>(text)
                        .unwrap();
                    for (byte, character) in source
                        .char_indices()
                        .filter(|(_, character)| !character.is_whitespace())
                    {
                        let mut covered = false;
                        for line in block.buffer().lines() {
                            for run in line.runs() {
                                for cluster in run.clusters() {
                                    covered |= cluster.text_range().contains(&byte);
                                }
                            }
                        }
                        assert!(
                            covered,
                            "source character {character:?} byte{byte} belongs to actual shaped cluster"
                        );
                    }
                    for method in ["keys", "wheel", "touch"] {
                        key(&mut app, KeyCode::Home);
                        let glyph_count = app
                            .world()
                            .get::<bevy::text::TextLayoutInfo>(text)
                            .unwrap()
                            .glyphs
                            .len();
                        let line_count = app
                            .world()
                            .get::<bevy::text::ComputedTextBlock>(text)
                            .unwrap()
                            .buffer()
                            .lines()
                            .count();
                        let mut seen = vec![false; glyph_count];
                        let mut lines_seen = vec![false; line_count];
                        let point =
                            Vec2::new(rect(&app, root).center().x, rect(&app, root).min.y + 8.);
                        let mut finger = point;
                        if method == "touch" {
                            touch(&mut app, 1810, TouchPhase::Started, finger);
                        }
                        for _ in 0..=glyph_count * 2 + 1 {
                            observe(&app, text, &mut seen, &mut lines_seen);
                            if seen.iter().all(|seen| *seen)
                                && (source.is_empty() || lines_seen.iter().all(|seen| *seen))
                            {
                                break;
                            }
                            let node = app.world().get::<ComputedNode>(viewport).unwrap();
                            let before = node.scroll_position.y;
                            let max_page = node.size().y
                                - app
                                    .world()
                                    .get::<bevy::text::ComputedTextBlock>(text)
                                    .unwrap()
                                    .buffer()
                                    .lines()
                                    .map(|line| line.metrics().line_height)
                                    .reduce(f32::max)
                                    .unwrap_or(0.);
                            match method {
                                "keys" => key(&mut app, KeyCode::PageDown),
                                "wheel" => wheel(&mut app, point, -4., MouseScrollUnit::Pixel),
                                "touch" => {
                                    finger.y += 4.;
                                    touch(&mut app, 1810, TouchPhase::Moved, finger);
                                }
                                _ => unreachable!(),
                            }
                            let after = app
                                .world()
                                .get::<ComputedNode>(viewport)
                                .unwrap()
                                .scroll_position
                                .y;
                            if method == "keys" {
                                assert!(
                                    after - before <= max_page,
                                    "actual physical page retains a FULL actual line advance, without tolerance"
                                );
                            }
                            if after <= before {
                                let text_node = app.world().get::<ComputedNode>(text).unwrap();
                                let origin = app
                                    .world()
                                    .get::<UiGlobalTransform>(text)
                                    .unwrap()
                                    .translation
                                    - text_node.size() / 2.;
                                let clip = app.world().get::<CalculatedClip>(text).unwrap().clip;
                                let layout =
                                    app.world().get::<bevy::text::TextLayoutInfo>(text).unwrap();
                                let viewport_node =
                                    app.world().get::<ComputedNode>(viewport).unwrap();
                                eprintln!(
                                    "READER_REACH_STOP source_bytes={} glyphs={} clip={clip:?} viewport={:?} content={:?} raw={} actual={} text_size={:?} layout_size={:?} missing_lines={:?}",
                                    source.len(),
                                    glyph_count,
                                    viewport_node.size(),
                                    viewport_node.content_size(),
                                    position(&app, viewport),
                                    viewport_node.scroll_position.y,
                                    text_node.size(),
                                    layout.size,
                                    lines_seen
                                        .iter()
                                        .enumerate()
                                        .filter(|(_, seen)| !**seen)
                                        .collect::<Vec<_>>()
                                );
                                for (index, glyph) in layout
                                    .glyphs
                                    .iter()
                                    .enumerate()
                                    .filter(|(index, _)| !seen[*index])
                                {
                                    let ink = Rect::from_center_size(
                                        origin + glyph.position,
                                        glyph.atlas_info.rect.size(),
                                    );
                                    let image = app
                                        .world()
                                        .resource::<Assets<Image>>()
                                        .get(glyph.atlas_info.texture)
                                        .unwrap();
                                    let data = image
                                        .data
                                        .as_ref()
                                        .expect("real CPU-persistent glyph atlas");
                                    let mut opaque = 0;
                                    let mut clipped = 0;
                                    let mut min = Vec2::splat(f32::INFINITY);
                                    let mut max = Vec2::splat(f32::NEG_INFINITY);
                                    for y in 0..glyph.atlas_info.rect.height() as usize {
                                        for x in 0..glyph.atlas_info.rect.width() as usize {
                                            let at = ((glyph.atlas_info.rect.min.y as usize + y)
                                                * image.texture_descriptor.size.width as usize
                                                + glyph.atlas_info.rect.min.x as usize
                                                + x)
                                                * 4;
                                            if data[at + 3] > 0 {
                                                let point = ink.min
                                                    + Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                                                opaque += 1;
                                                min = min.min(point);
                                                max = max.max(point);
                                                if !clip.contains(point) {
                                                    clipped += 1;
                                                }
                                            }
                                        }
                                    }
                                    eprintln!(
                                        "READER_UNREACHED_GLYPH index={index} line={} ink={ink:?} atlas={:?} nonzero_alpha_pixels={opaque} clipped_alpha_pixels={clipped} opaque_centers={min:?}..{max:?}",
                                        glyph.line_index, glyph.atlas_info.rect
                                    );
                                }
                            }
                            assert!(
                                after > before,
                                "input progress stopped before all actual glyphs/whole lines reached: {width}/{scale}/{effects}/{populated}/{method}; missing={:?}",
                                seen.iter()
                                    .enumerate()
                                    .filter(|(_, seen)| !**seen)
                                    .collect::<Vec<_>>()
                            );
                            assert_eq!(
                                app.world().get::<Text>(text).unwrap().0,
                                source,
                                "no raw Unicode/newline/ligature replacement"
                            );
                        }
                        if method == "touch" {
                            touch(&mut app, 1810, TouchPhase::Ended, finger);
                        }
                        assert!(
                            seen.iter().all(|seen| *seen),
                            "every actual atlas glyph reachable {width}/{scale}/{method}"
                        );
                        assert!(
                            source.is_empty() || lines_seen.iter().all(|seen| *seen),
                            "every whole measured line reachable {width}/{scale}/{method}"
                        );
                        eprintln!(
                            "READER_CHAR_REACH width={width} scale={scale} effects={effects} populated={populated} method={method} source_bytes={} glyphs={glyph_count} lines={line_count}",
                            source.len()
                        );
                    }
                    // Real End resolves the NEW measured maximum. Test-only CPU
                    // atlas alpha scan proves painted descenders, not padding.
                    key(&mut app, KeyCode::End);
                    let node = app.world().get::<ComputedNode>(viewport).unwrap();
                    assert_eq!(
                        node.scroll_position.y,
                        (node.content_size().y - node.size().y).max(0.).floor()
                    );
                    if populated {
                        let node = app.world().get::<ComputedNode>(text).unwrap();
                        let origin = app
                            .world()
                            .get::<UiGlobalTransform>(text)
                            .unwrap()
                            .translation
                            - node.size() / 2.;
                        let clip = app.world().get::<CalculatedClip>(text).unwrap().clip;
                        let layout = app.world().get::<bevy::text::TextLayoutInfo>(text).unwrap();
                        let last = layout
                            .glyphs
                            .iter()
                            .map(|glyph| glyph.line_index)
                            .max()
                            .unwrap();
                        let mut pixels = 0;
                        let mut clipped = 0;
                        for glyph in layout
                            .glyphs
                            .iter()
                            .filter(|glyph| glyph.line_index == last)
                        {
                            let ink = Rect::from_center_size(
                                origin + glyph.position,
                                glyph.atlas_info.rect.size(),
                            );
                            let image = app
                                .world()
                                .resource::<Assets<Image>>()
                                .get(glyph.atlas_info.texture)
                                .unwrap();
                            let data = image.data.as_ref().unwrap();
                            for y in 0..glyph.atlas_info.rect.height() as usize {
                                for x in 0..glyph.atlas_info.rect.width() as usize {
                                    let at = ((glyph.atlas_info.rect.min.y as usize + y)
                                        * image.texture_descriptor.size.width as usize
                                        + glyph.atlas_info.rect.min.x as usize
                                        + x)
                                        * 4;
                                    if data[at + 3] > 0 {
                                        pixels += 1;
                                        if !clip.contains(
                                            ink.min + Vec2::new(x as f32 + 0.5, y as f32 + 0.5),
                                        ) {
                                            clipped += 1;
                                        }
                                    }
                                }
                            }
                        }
                        assert!(pixels > 0);
                        assert_eq!(
                            clipped, 0,
                            "all painted last-line pixels visible at real End"
                        );
                        eprintln!(
                            "READER_END_PAINT width={width} scale={scale} effects={effects} pixels={pixels} clipped={clipped}"
                        );
                    }
                }
            }
        }
    }
}
