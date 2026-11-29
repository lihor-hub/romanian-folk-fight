//! One constrained desktop scroll viewport, using read-only live obstacles.
//! No combat position authority, animation clock, or responsive fallback lives here.
use super::*;
use crate::core::{logical_node_rect, screen_point_for_world_point};
use crate::ui_widgets::focus::InputFocus;

const CLEARANCE: f32 = 8.0;

#[derive(Component)]
pub(in crate::combat) struct DesktopBannerViewport {
    pub required_height: f32,
}

/// Largest safe interval; equal lengths prefer the existing bottom anchor.
/// Unsupported tiny geometries return no interval, never a negative size.
fn free_interval(top: f32, bottom: f32, obstacles: &mut [(f32, f32)]) -> Option<(f32, f32)> {
    if bottom <= top {
        return None;
    }
    obstacles.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut cursor = top;
    let mut best = None;
    let mut consider = |start: f32, end: f32| {
        if end > start && best.is_none_or(|(a, b)| end - start >= b - a) {
            best = Some((start, end));
        }
    };
    for &(start, end) in obstacles.iter() {
        if end <= cursor || start >= bottom {
            continue;
        }
        consider(cursor, start.min(bottom));
        cursor = cursor.max(end);
        if cursor >= bottom {
            break;
        }
    }
    consider(cursor, bottom);
    best
}

pub(super) fn readable_rect(center: Vec2, letterbox: LetterboxRect) -> Rect {
    let half = crate::arena::FIGHTER_SIZE / 2.0;
    Rect::from_corners(
        screen_point_for_world_point(center - half, letterbox),
        screen_point_for_world_point(center + half, letterbox),
    )
}

type FighterRoots<'w, 's> = Query<
    'w,
    's,
    (&'static Transform, Has<PlayerFighter>),
    Or<(With<PlayerFighter>, With<EnemyFighter>)>,
>;

#[derive(bevy::ecs::system::SystemParam)]
pub(in crate::combat) struct DesktopObstacles<'w, 's> {
    viewport: Res<'w, ViewportInfo>,
    letterbox: Res<'w, LetterboxRect>,
    positions: Res<'w, DuelPositions>,
    panels: Query<
        'w,
        's,
        (&'static ComputedNode, &'static UiGlobalTransform),
        With<super::super::hud::FighterPanelRoot>,
    >,
    logs: Query<
        'w,
        's,
        (&'static ComputedNode, &'static UiGlobalTransform),
        With<super::super::hud::LogPanelRoot>,
    >,
    fighters: FighterRoots<'w, 's>,
}

pub(in crate::combat) fn fit_desktop_banner(
    scene: DesktopObstacles,
    mut banner: Query<&mut Node, With<ActionBarRoot>>,
    mut content: Query<(
        Entity,
        &DesktopBannerViewport,
        &ComputedNode,
        &UiGlobalTransform,
        &mut ScrollPosition,
    )>,
    actions: Query<(&ComputedNode, &UiGlobalTransform), With<ActionButton>>,
    mut focus: ResMut<InputFocus>,
    mut previous_viewport: Local<Option<(Entity, Rect)>>,
) {
    let DesktopObstacles {
        viewport,
        letterbox,
        positions,
        panels,
        logs,
        fighters,
    } = scene;
    if viewport.is_mobile {
        *previous_viewport = None;
        return;
    }
    let Ok((entity, content, computed, transform, mut scroll)) = content.single_mut() else {
        *previous_viewport = None;
        return;
    };
    let Ok(mut node) = banner.single_mut() else {
        *previous_viewport = None;
        return;
    };
    // Our previous cap may have collapsed this viewport to zero. Recompute
    // from external geometry regardless; its rect only adapts scroll/focus.
    let left = letterbox.position.x + BANNER_MARGIN;
    let right = left + BANNER_WIDTH;
    let overlaps_x = |rect: Rect| rect.min.x < right && rect.max.x > left;
    let mut top = letterbox.position.y + BANNER_MARGIN;
    for (computed, transform) in &panels {
        let rect = logical_node_rect(transform, computed);
        if overlaps_x(rect) {
            top = top.max(rect.max.y + CLEARANCE);
        }
    }
    let bottom = letterbox.position.y + letterbox.size.y - BANNER_MARGIN;
    let mut obstacles = Vec::new();
    let mut exclude = |rect: Rect| {
        if overlaps_x(rect) {
            obstacles.push((rect.min.y - CLEARANCE, rect.max.y + CLEARANCE));
        }
    };
    for (computed, transform) in &logs {
        exclude(logical_node_rect(transform, computed));
    }
    // Union of rest/destination and current rendered footprints covers the
    // complete straight footwork trajectory without driving displacement.
    for side in [CombatSide::Player, CombatSide::Enemy] {
        let center = crate::arena::staged_fighter_transform(positions.x_of(side))
            .translation
            .truncate();
        let mut rect = readable_rect(center, *letterbox);
        for (transform, player) in &fighters {
            if player == (side == CombatSide::Player) {
                rect = rect.union(readable_rect(transform.translation.truncate(), *letterbox));
            }
        }
        exclude(rect);
    }
    let (start, end) = free_interval(top, bottom, &mut obstacles).unwrap_or((bottom, bottom));
    let cap = (end - start)
        .min(letterbox.size.y * BANNER_MAX_HEIGHT_PERCENT / 100.0)
        .min(content.required_height)
        .max(0.0);
    let height = Val::Px(cap);
    let bottom = Val::Px((letterbox.position.y + letterbox.size.y - end).max(BANNER_MARGIN));
    if node.max_height != height {
        node.max_height = height;
    }
    if node.bottom != bottom {
        node.bottom = bottom;
    }
    // Cache geometry only, never an obstacle/placement input. Scroll changes
    // ComputedNode too, but does not move/resize this viewport's own rect.
    let rect = logical_node_rect(transform, computed);
    if !rect.min.is_finite() || !rect.max.is_finite() {
        *previous_viewport = None;
        return;
    }
    let geometry_changed = *previous_viewport != Some((entity, rect));
    *previous_viewport = Some((entity, rect));
    if geometry_changed && computed.size().y > 0.0 {
        // Layout clamps its resolved PHYSICAL offset, not raw ScrollPosition.
        // On growth, align raw logical offset with what is actually displayed
        // before the existing focus helper adds its visible-geometry delta.
        // Stable-geometry wheel updates must never pass through this branch.
        let resolved = computed.scroll_position * computed.inverse_scale_factor();
        if resolved.is_finite() && scroll.0 != resolved {
            scroll.0 = resolved;
        }
        // No reveal into a zero-height viewport: no row can be made visible.
        // Cache it nevertheless, so zero→positive is a real geometry change.
        if focus
            .get()
            .is_some_and(|entity| actions.get(entity).is_ok())
        {
            focus.set_changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn largest_interval_merges_obstacles_and_prefers_bottom_on_ties() {
        assert_eq!(
            free_interval(132.0, 584.0, &mut [(359.8, 535.8)]),
            Some((132.0, 359.8))
        );
        assert_eq!(
            free_interval(0.0, 100.0, &mut [(40.0, 60.0)]),
            Some((60.0, 100.0))
        );
        assert_eq!(
            free_interval(0.0, 100.0, &mut [(20.0, 60.0), (40.0, 80.0)]),
            Some((80.0, 100.0))
        );
        assert_eq!(free_interval(10.0, 5.0, &mut []), None);
        assert_eq!(free_interval(0.0, 10.0, &mut [(-1.0, 11.0)]), None);
    }
}
