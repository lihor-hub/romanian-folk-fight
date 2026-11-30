//! Shared UI building blocks used by more than one screen: the button
//! bundles from the main-menu pattern, the attribute +/- allocation row
//! shared by character creation and the level-up panel, and the
//! wheel/touch-drag scroll behavior (#31) shared by the shop and creation
//! screens.

pub mod attribute_row;
pub mod focus;

use bevy::ecs::{entity::ContainsEntity, system::SystemParam};
use bevy::input::mouse::MouseWheel;
use bevy::picking::{
    hover::HoverMap,
    pointer::{PointerId, PointerInteraction, PointerLocation},
};
use bevy::prelude::*;

use crate::core::UiFont;
use crate::theme::{BUTTON_NORMAL, CREAM};
use focus::{Focusable, TabIndex};

/// Registers the input types [`scroll_with_wheel_and_touch`] reads
/// (`MouseWheel` messages, the `Touches` resource) so screens that use
/// [`Scrollable`] work in headless test apps that skip the full
/// `InputPlugin`/`WindowPlugin` stack. Idempotent — safe to add from more
/// than one screen plugin.
pub struct ScrollInputPlugin;

/// Existing pointer drivers and associated reader keys precede text projection.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ScrollInputSet;

/// UI-only input observation. No gameplay action, history ID or owner clock.
#[derive(Message, Clone, Copy)]
pub struct ScrollRegionInput {
    pub viewport: Entity,
    pub end: bool,
}

impl Plugin for ScrollInputPlugin {
    fn build(&self, app: &mut App) {
        if app.is_plugin_added::<Self>() {
            return;
        }
        app.add_message::<ScrollRegionInput>()
            .configure_sets(Update, ScrollInputSet.after(focus::FocusNavigationSet))
            .add_systems(Update, scroll_reader_keys.in_set(ScrollInputSet))
            .add_message::<MouseWheel>()
            .add_message::<bevy::input::touch::TouchInput>()
            .add_message::<bevy::window::WindowFocused>()
            .init_resource::<Touches>()
            .init_resource::<ScrollCapture>()
            .add_systems(
                PreUpdate,
                collect_scroll_capture
                    .after(bevy::picking::PickingSystems::Last)
                    .after(bevy::input::InputSystems),
            )
            .add_systems(Last, validate_scroll_capture);
    }

    fn is_unique(&self) -> bool {
        false
    }
}

/// Marker for a scrollable `Node` (must also carry `Overflow::scroll_y()`
/// and a `ScrollPosition`). Lets the shop and creation screens (#31) scroll
/// their content into view on short viewports via mouse wheel, trackpad, or
/// a touch drag — Bevy UI clips and offsets children from `ScrollPosition`
/// automatically; this system just drives that value from input.
#[derive(Component)]
pub struct Scrollable;

/// A read-only focus region's one owned scroll viewport. The region MUST
/// already be fully visible with its focus outline in a measured safe area;
/// it is not descendant content requiring automatic ancestor reveal. Focus
/// skips ancestor-auto-scroll for this association ONLY. Existing targets
/// without it keep their legacy behavior. Not a focus resource/input driver.
#[derive(Component, Debug, Clone, Copy)]
pub struct ScrollTarget(pub Entity);

#[derive(Clone, Copy, PartialEq, Eq)]
struct ScrollContext {
    association: Entity,
    modal: Option<Entity>,
}

#[derive(Clone, Copy)]
struct CapturedScroll {
    id: u64,
    owner: Entity,
    window: Entity,
}

/// Bounded input bookkeeping, shared across existing screen-driver instances.
/// No queued gestures/history/timers; at most one captured touch.
#[derive(Resource, Default)]
pub struct ScrollCapture {
    context: Option<ScrollContext>,
    touch: Option<CapturedScroll>,
    unfocused: Option<Entity>,
    touch_applied: bool,
    last_wheel: Option<usize>,
}

#[cfg(test)]
impl ScrollCapture {
    /// Read-only native-test observation, never a setter or browser bridge.
    pub(crate) fn captured_owner(&self) -> Option<Entity> {
        self.touch.map(|touch| touch.owner)
    }
}

type ScrollViewRead<'w, 's> = Query<
    'w,
    's,
    (
        &'static Node,
        &'static ComputedNode,
        &'static InheritedVisibility,
    ),
    With<Scrollable>,
>;
type ScrollAssociationRead<'w, 's> = Query<
    'w,
    's,
    (
        Entity,
        &'static ScrollTarget,
        &'static Node,
        &'static ComputedNode,
        &'static InheritedVisibility,
    ),
>;

#[derive(SystemParam)]
pub struct ScrollRouting<'w, 's> {
    associations: ScrollAssociationRead<'w, 's>,
    views: ScrollViewRead<'w, 's>,
    parents: Query<'w, 's, &'static ChildOf>,
    modals: Query<'w, 's, (Entity, &'static focus::TabGroup)>,
    stack: Option<Res<'w, bevy::ui::UiStack>>,
    node_visibility: Query<'w, 's, (&'static Node, &'static InheritedVisibility)>,
    pointers: Query<
        'w,
        's,
        (
            &'static PointerId,
            &'static PointerLocation,
            &'static PointerInteraction,
        ),
    >,
    hover: Option<Res<'w, HoverMap>>,
    windows: Query<'w, 's, &'static Window>,
}

impl ScrollRouting<'_, '_> {
    fn visible(node: &Node, computed: &ComputedNode, inherited: &InheritedVisibility) -> bool {
        node.display != Display::None
            && inherited.get()
            && computed.size().is_finite()
            && computed.size().min_element() > 0.
    }
    fn hierarchy_visible(&self, mut entity: Entity) -> bool {
        loop {
            if let Ok((node, inherited)) = self.node_visibility.get(entity)
                && (node.display == Display::None || !inherited.get())
            {
                return false;
            }
            let Ok(parent) = self.parents.get(entity) else {
                return true;
            };
            entity = parent.parent();
        }
    }
    fn view_visible(&self, entity: Entity) -> bool {
        self.views
            .get(entity)
            .is_ok_and(|(node, computed, inherited)| Self::visible(node, computed, inherited))
            && self.hierarchy_visible(entity)
    }
    fn context(&self) -> Option<ScrollContext> {
        let association = self
            .associations
            .iter()
            .filter(|(entity, target, node, computed, inherited)| {
                Self::visible(node, computed, inherited)
                    && self.hierarchy_visible(*entity)
                    && self.view_visible(target.0)
            })
            .map(|(entity, ..)| entity)
            .min()?;
        let modal = self
            .modals
            .iter()
            .filter(|(entity, group)| group.modal && self.hierarchy_visible(*entity))
            .max_by_key(|(entity, group)| {
                (
                    self.stack
                        .as_ref()
                        .and_then(|stack| stack.uinodes.iter().position(|node| node == entity)),
                    group.order,
                    *entity,
                )
            })
            .map(|(entity, _)| entity);
        Some(ScrollContext { association, modal })
    }
    fn inside(&self, mut child: Entity, ancestor: Entity) -> bool {
        loop {
            if child == ancestor {
                return true;
            }
            let Ok(parent) = self.parents.get(child) else {
                return false;
            };
            child = parent.parent();
        }
    }
    fn window_active(&self, window: Entity, blocked: Option<Entity>) -> bool {
        blocked != Some(window) && self.windows.get(window).is_ok_and(|window| window.focused)
    }
    fn owner(
        &self,
        pointer: PointerId,
        window: Entity,
        context: ScrollContext,
        blocked: Option<Entity>,
    ) -> Option<Entity> {
        if !self.window_active(window, blocked) {
            return None;
        }
        let (_, location, interaction) = self.pointers.iter().find(|(id, ..)| **id == pointer)?;
        let location = location.location()?;
        let bevy::camera::NormalizedRenderTarget::Window(target) = location.target else {
            return None;
        };
        if target.entity() != window {
            return None;
        }
        let (hit, _) = interaction.get_nearest_hit()?;
        if !self.hover.as_ref()?.0.get(&pointer)?.contains_key(hit) {
            return None;
        }
        let mut current = *hit;
        loop {
            if self.view_visible(current) {
                return context
                    .modal
                    .is_none_or(|modal| self.inside(current, modal) || self.inside(modal, current))
                    .then_some(current);
            }
            if let Ok((_, target, node, computed, inherited)) = self.associations.get(current)
                && Self::visible(node, computed, inherited)
                && self.view_visible(target.0)
            {
                return context
                    .modal
                    .is_none_or(|modal| self.inside(current, modal) || self.inside(modal, target.0))
                    .then_some(target.0);
            }
            current = self.parents.get(current).ok()?.parent();
        }
    }
    fn sync(&self, capture: &mut ScrollCapture, touches: &Touches) {
        let context = self.context();
        if context != capture.context {
            capture.context = context;
            capture.touch = None;
        }
        if capture.touch.is_some_and(|touch| {
            touches.get_pressed(touch.id).is_none()
                || !self.view_visible(touch.owner)
                || !self.window_active(touch.window, capture.unfocused)
        }) {
            capture.touch = None;
        }
    }
}

fn collect_scroll_capture(
    mut starts: MessageReader<bevy::input::touch::TouchInput>,
    mut focus_events: MessageReader<bevy::window::WindowFocused>,
    touches: Res<Touches>,
    routing: ScrollRouting,
    mut capture: ResMut<ScrollCapture>,
) {
    capture.touch_applied = false;
    for event in focus_events.read() {
        if event.focused {
            if capture.unfocused == Some(event.window) {
                capture.unfocused = None;
            }
        } else {
            capture.unfocused = Some(event.window);
            if capture
                .touch
                .is_some_and(|touch| touch.window == event.window)
            {
                capture.touch = None;
            }
        }
    }
    routing.sync(&mut capture, &touches);
    for event in starts.read() {
        use bevy::input::touch::TouchPhase;
        match event.phase {
            TouchPhase::Started if capture.touch.is_none() && touches.just_pressed(event.id) => {
                if let Some(context) = capture.context
                    && let Some(owner) = routing.owner(
                        PointerId::Touch(event.id),
                        event.window,
                        context,
                        capture.unfocused,
                    )
                {
                    capture.touch = Some(CapturedScroll {
                        id: event.id,
                        owner,
                        window: event.window,
                    });
                }
            }
            TouchPhase::Ended | TouchPhase::Canceled
                if capture.touch.is_some_and(|touch| touch.id == event.id) =>
            {
                capture.touch = None;
            }
            _ => {}
        }
    }
}

/// Page advance comes from the live shaped text, not font-size arithmetic.
/// Only the focused eligible associated read-only region receives these four
/// keys; navigation/action/escape/digit keys retain their existing paths.
fn scroll_reader_keys(
    keys: Option<Res<ButtonInput<KeyCode>>>,
    focus: Option<Res<focus::InputFocus>>,
    routing: ScrollRouting,
    associations: Query<&ScrollTarget>,
    mut views: Query<(&ComputedNode, &Children, &mut ScrollPosition), With<Scrollable>>,
    blocks: Query<&bevy::text::ComputedTextBlock>,
    mut applied: MessageWriter<ScrollRegionInput>,
) {
    let Some(keys) = keys else {
        return;
    };
    let Some(owner) = focus.as_ref().and_then(|focus| focus.get()) else {
        return;
    };
    let Ok(target) = associations.get(owner) else {
        return;
    };
    let Some(context) = routing.context() else {
        return;
    };
    if !routing.view_visible(target.0)
        || context
            .modal
            .is_some_and(|modal| !routing.inside(owner, modal))
    {
        return;
    }
    let Ok((node, children, mut scroll)) = views.get_mut(target.0) else {
        return;
    };
    let unit = node.inverse_scale_factor();
    let maximum = ((node.content_size().y - node.size().y) * unit).max(0.);
    let end = keys.just_pressed(KeyCode::End);
    let next = if end {
        maximum
    } else if keys.just_pressed(KeyCode::Home) {
        0.
    } else if keys.just_pressed(KeyCode::PageUp) || keys.just_pressed(KeyCode::PageDown) {
        let Some(line) = children
            .iter()
            .filter_map(|child| blocks.get(child).ok())
            .flat_map(|block| {
                block
                    .buffer()
                    .lines()
                    .map(|line| line.metrics().line_height * unit)
            })
            .filter(|height| height.is_finite() && *height > 0.)
            .reduce(f32::max)
        else {
            return;
        };
        // Engine scroll application floors physical pixels. Round the page
        // DOWN on that same grid, starting from actual applied scroll, so a
        // fractional target cannot erase part of the required full-line overlap.
        let advance = ((node.size().y * unit - line) / unit).floor();
        if advance <= 0. {
            return;
        }
        let direction = if keys.just_pressed(KeyCode::PageUp) {
            -1.
        } else {
            1.
        };
        ((node.scroll_position.y + direction * advance) * unit).clamp(0., maximum)
    } else {
        return;
    };
    if next != scroll.0.y || end {
        scroll.0.y = next;
        applied.write(ScrollRegionInput {
            viewport: target.0,
            end,
        });
    }
}

fn validate_scroll_capture(
    touches: Res<Touches>,
    routing: ScrollRouting,
    mut capture: ResMut<ScrollCapture>,
) {
    routing.sync(&mut capture, &touches);
}

/// The existing screen-gated wheel/touch driver (not registered here).
/// With a visibly eligible [`ScrollTarget`], actual engine picking admits at
/// most one nearest owner; missing/blocked/mismatched-window hits admit none.
/// Focus never grants pointer ownership. One shared touch capture survives
/// movement but is invalidated independently of this driver's run conditions.
///
/// With no eligible association the original broadcast loop below is retained
/// verbatim, including its unit/sign/clamp and summed multi-touch semantics.
/// Existing creation/shop/settings gates outside opt-in are not migrated.
/// Shared scoped message identity/touch-once bookkeeping prevents double deltas;
/// no extra driver or per-event wrapper is installed. Bevy UI resolves upper
/// content bounds during layout, as before.
pub fn scroll_with_wheel_and_touch(
    mut wheel: MessageReader<MouseWheel>,
    touches: Res<Touches>,
    routing: ScrollRouting,
    mut capture: ResMut<ScrollCapture>,
    mut applied: MessageWriter<ScrollRegionInput>,
    mut scrollables: Query<&mut ScrollPosition, With<Scrollable>>,
) {
    routing.sync(&mut capture, &touches);
    if let Some(context) = capture.context {
        for (event, id) in wheel.read_with_id() {
            if capture.last_wheel.is_some_and(|last| id.id <= last) {
                continue;
            }
            capture.last_wheel = Some(id.id);
            if let Some(owner) =
                routing.owner(PointerId::Mouse, event.window, context, capture.unfocused)
                && let Ok(mut scroll) = scrollables.get_mut(owner)
            {
                let before = scroll.0.y;
                scroll.0.y = (scroll.0.y - event.y).max(0.);
                if scroll.0.y != before {
                    applied.write(ScrollRegionInput {
                        viewport: owner,
                        end: false,
                    });
                }
            }
        }
        if !capture.touch_applied {
            capture.touch_applied = true;
            if let Some(active) = capture.touch
                && let Some(touch) = touches.get_pressed(active.id)
                && let Ok(mut scroll) = scrollables.get_mut(active.owner)
            {
                // Same sign/clamping as the retained legacy helper below.
                let before = scroll.0.y;
                scroll.0.y = (scroll.0.y + touch.delta().y).max(0.);
                if scroll.0.y != before {
                    applied.write(ScrollRegionInput {
                        viewport: active.owner,
                        end: false,
                    });
                }
            }
        }
        return;
    }
    // Exact legacy no-association path; no pointer/picking requirement and no
    // migration of unrelated menus or their existing multi-touch semantics.
    let mut delta_y = 0.0;
    for event in wheel.read() {
        delta_y += event.y;
    }
    for touch in touches.iter() {
        delta_y -= touch.delta().y;
    }
    if delta_y == 0.0 {
        return;
    }
    for mut scroll in &mut scrollables {
        scroll.0.y -= delta_y;
        scroll.0.y = scroll.0.y.max(0.0);
    }
}

/// A small square button (name arrows, `-` / `+`).
pub fn small_button(label: &str, ui_font: &UiFont) -> impl Bundle {
    button_bundle(label, Val::Px(48.0), Val::Px(48.0), 24.0, ui_font)
}

/// A wide button (confirm, back, screen navigation), sized like the
/// main-menu buttons.
pub fn wide_button(label: &str, ui_font: &UiFont) -> impl Bundle {
    button_bundle(label, Val::Px(260.0), Val::Px(56.0), 24.0, ui_font)
}

/// A [`wide_button`] whose label text additionally carries `text_marker`, for
/// callers that update the label at runtime (e.g. the settings overlay's mute
/// toggle).
pub fn wide_button_labeled(label: &str, text_marker: impl Bundle, ui_font: &UiFont) -> impl Bundle {
    labeled_button_bundle(
        label,
        Val::Px(260.0),
        Val::Px(56.0),
        24.0,
        text_marker,
        ui_font,
    )
}

/// A button with a centered text label, mirroring the main-menu buttons.
pub fn button_bundle(
    label: &str,
    width: Val,
    height: Val,
    font_size: f32,
    ui_font: &UiFont,
) -> impl Bundle {
    labeled_button_bundle(label, width, height, font_size, (), ui_font)
}

/// The shared shape behind every button helper: the label text carries
/// `text_marker` (`()` when the caller never touches the label again).
///
/// Every button built through this helper is [`Focusable`] with `TabIndex(0)`
/// (#216): the caller only has to wrap the screen's focusable root in a
/// [`focus::TabGroup`] (see that module's registration API) for the button to
/// join keyboard/gamepad tab order automatically -- including a button the
/// caller marks `crate::menu::DisabledButton` afterwards, which per that
/// module's own contract must *stay* focusable so its disabled reason is
/// still reachable, just inert on activation. This is why every current and
/// future screen using [`button_bundle`], [`wide_button`],
/// [`wide_button_labeled`], or [`small_button`] gets #216's rollout "for
/// free" and never needs its own bespoke focus wiring.
pub fn labeled_button_bundle(
    label: &str,
    width: Val,
    height: Val,
    font_size: f32,
    text_marker: impl Bundle,
    ui_font: &UiFont,
) -> impl Bundle {
    (
        Button,
        Focusable,
        TabIndex(0),
        Node {
            width,
            height,
            // #216: a button is an interactive target with a hard 44px
            // floor (`theme::MIN_TOUCH_TARGET`) -- never let a tight flex
            // row squeeze it below its designed size (the row's text slots,
            // which have no minimum, absorb the deficit instead). The
            // `touch-targets` browser gate measures the *rendered* box, so
            // a squeezed button fails the run even when its authored width
            // was compliant.
            flex_shrink: 0.0,
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(BUTTON_NORMAL),
        children![(
            Text::new(label),
            ui_font.text_font(font_size),
            TextColor(CREAM),
            text_marker,
        )],
    )
}
