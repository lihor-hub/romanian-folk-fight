//! UI-local frozen-projection anchoring. No history IDs, timers, or actor state.
use super::*;
use bevy::text::{ComputedTextBlock, TextLayoutInfo};

/// Maps the engine's real visual clusters to its positioned atlas glyphs. The
/// byte address always belongs to the unchanged displayed UTF-8 projection;
/// it is not a combat-history ID or a guessed character/line-height ratio.
/// Addresses are source UTF-8 cluster boundaries + text span + glyph ordinal:
/// combining/ligature clusters need not be one glyph per character. No string
/// or glyph-ID matching substitutes another occurrence. Clip and returned ink
/// offset are PHYSICAL units: never subtract separately rounded logical world
/// coordinates (which loses exact offsets at fractional DPR).
pub(crate) fn log_glyph_anchor(
    node: &ComputedNode,
    transform: &UiGlobalTransform,
    layout: &TextLayoutInfo,
    block: &ComputedTextBlock,
    clip: Rect,
    wanted: Option<(usize, usize, usize)>,
) -> Option<(usize, usize, usize, f32)> {
    let origin = transform.translation - node.size() / 2.;
    let mut index = 0;
    for (line_index, line) in block.buffer().lines().enumerate() {
        for run in line.runs() {
            for cluster in run.visual_clusters() {
                let range = cluster.text_range();
                for (ordinal, glyph) in cluster.glyphs().enumerate() {
                    // Same representable font glyph domain as TextPipeline.
                    if u16::try_from(glyph.id).is_err() {
                        continue;
                    }
                    let positioned = layout.glyphs.get(index)?;
                    index += 1;
                    if positioned.line_index != line_index {
                        return None;
                    }
                    let ink = Rect::from_center_size(
                        origin + positioned.position,
                        positioned.atlas_info.rect.size(),
                    );
                    if ink.width() <= 0. || ink.height() <= 0. {
                        continue;
                    }
                    if let Some((byte, span, glyph)) = wanted {
                        if range.contains(&byte)
                            && positioned.section_index == span
                            && ordinal == glyph
                        {
                            return Some((byte, span, ordinal, ink.min.y - clip.min.y));
                        }
                    } else {
                        let visible = ink.intersect(clip);
                        if visible.width() > 0. && visible.height() > 0. {
                            return Some((
                                range.start,
                                positioned.section_index,
                                ordinal,
                                ink.min.y - clip.min.y,
                            ));
                        }
                    }
                }
            }
        }
    }
    None
}

const LOG_NAME: &str = "Jurnalul luptei";
const LOG_INSTRUCTIONS: &str = "Jurnal numai pentru citire. PageUp și PageDown derulează; Home la început, End la final. Tab iese din jurnal.";

pub(in crate::combat) fn log_accessibility() -> bevy::a11y::AccessibilityNode {
    let mut node = accesskit::Node::new(accesskit::Role::Log);
    node.set_label(LOG_NAME);
    node.set_description(LOG_INSTRUCTIONS);
    node.set_read_only();
    node.into()
}

/// Bevy's image tint updater assigns Image role/name even on a custom widget.
/// Reassert ONLY this growth widget's semantics after its normal UI systems,
/// preserving real computed bounds/transforms/focus and the single child value.
pub(in crate::combat) fn sync_log_accessibility(
    mut nodes: Query<&mut bevy::a11y::AccessibilityNode, With<BoundedPhoneLog>>,
) {
    for mut node in &mut nodes {
        if node.role() != accesskit::Role::Log
            || node.label() != Some(LOG_NAME)
            || node.description() != Some(LOG_INSTRUCTIONS)
            || !node.is_read_only()
            || node.value().is_some()
        {
            node.set_role(accesskit::Role::Log);
            node.set_label(LOG_NAME);
            node.set_description(LOG_INSTRUCTIONS);
            node.set_read_only();
            node.clear_value();
        }
    }
}

/// Include measured outlying painted glyphs in this growth-only scroll
/// content's intrinsic extent. Bounds are content-local and independent of
/// its own size/scroll, so the next real layout converges without feedback.
/// No pixel scanning, guessed +1, font/width/inset change or extra line.
pub(in crate::combat) fn measure_log_painted_extent(
    regions: Query<&BoundedPhoneLog>,
    children: Query<&Children>,
    mut texts: Query<(&ComputedNode, &TextLayoutInfo, &mut Node), With<LogText>>,
) {
    for region in &regions {
        let Ok(children) = children.get(region.viewport) else {
            continue;
        };
        for child in children.iter() {
            let Ok((computed, layout, mut node)) = texts.get_mut(child) else {
                continue;
            };
            let unit = computed.inverse_scale_factor();
            if !unit.is_finite() || unit <= 0. {
                continue;
            }
            let mut lower = 0_f32;
            let mut upper = layout.size.y / unit;
            for glyph in &layout.glyphs {
                let half = glyph.atlas_info.rect.size() / 2.;
                lower = lower.min(glyph.position.y - half.y);
                upper = upper.max(glyph.position.y + half.y);
            }
            let top = (-lower).ceil() * unit;
            let minimum = upper.ceil() * unit;
            if node.min_height != Val::Px(minimum) {
                node.min_height = Val::Px(minimum);
            }
            if node.margin.top != Val::Px(top) {
                node.margin.top = Val::Px(top);
            }
        }
    }
}

/// Runs after genuine layout, shaping and clipping. A resize correction is
/// derived from the old visible glyph and new shaped cluster; the next real
/// layout consumes that scroll offset. Pending state retains the old anchor
/// until the new geometry resolves, never counting frames or waiting a timer.
pub(in crate::combat) fn settle_log_reader(
    mut regions: Query<&mut BoundedPhoneLog>,
    mut views: Query<(
        &ComputedNode,
        &UiGlobalTransform,
        &Children,
        &mut ScrollPosition,
    )>,
    texts: Query<
        (
            &ComputedNode,
            &UiGlobalTransform,
            &TextLayoutInfo,
            &ComputedTextBlock,
        ),
        With<LogText>,
    >,
) {
    for mut state in &mut regions {
        let Ok((node, transform, children, mut scroll)) = views.get_mut(state.viewport) else {
            continue;
        };
        if node.size().min_element() <= 0. {
            continue;
        }
        let unit = node.inverse_scale_factor();
        let signature = (node.size(), node.content_size(), unit);
        let changed = state.reader.layout.is_some_and(|old| old != signature);
        let maximum = ((node.content_size().y - node.size().y) * unit).max(0.);
        let clip = Rect::from_center_size(transform.translation, node.size());
        let Some((text_node, text_transform, layout, block)) =
            children.iter().find_map(|child| texts.get(child).ok())
        else {
            continue;
        };
        if state.reader.frozen.is_none() {
            state.reader.anchor = None;
            if changed && state.reader.follow_bottom {
                scroll.0.y = maximum;
            }
        } else if changed && !state.reader.user_scroll {
            #[cfg(test)]
            eprintln!(
                "READER_REFLOW before={} maximum={} old_anchor={:?} signature={:?} first={:?}",
                scroll.0.y,
                maximum,
                state.reader.anchor,
                signature,
                log_glyph_anchor(text_node, text_transform, layout, block, clip, None)
            );
            if let Some((byte, span, ordinal, offset)) = state.reader.anchor
                && let Some((_, _, _, actual)) = log_glyph_anchor(
                    text_node,
                    text_transform,
                    layout,
                    block,
                    clip,
                    Some((byte, span, ordinal)),
                )
            {
                #[cfg(test)]
                eprintln!(
                    "READER_REFLOW_LOOKUP byte={byte} wanted_offset={offset} actual_offset={actual} unclamped={}",
                    node.scroll_position.y + actual - offset
                );
                // Bevy floors/clamps the APPLIED offset in ComputedNode;
                // ScrollPosition itself may still exceed the new maximum.
                scroll.0.y = (node.scroll_position.y + actual - offset)
                    .clamp(0., (node.content_size().y - node.size().y).max(0.).floor())
                    * unit;
            }
        } else {
            // A natural new-row prefix must not replace the source reference
            // on idle frames (that would accumulate drift over repeated resizes).
            if state.reader.user_scroll || state.reader.anchor.is_none() {
                state.reader.anchor =
                    log_glyph_anchor(text_node, text_transform, layout, block, clip, None);
            }
        }
        state.reader.layout = Some(signature);
        state.reader.user_scroll = false;
    }
}
