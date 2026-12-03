//! Action descriptor contract (#189, a child of #143): the desktop combat
//! palette ([`super::action_palette`]) renders and behaves entirely from
//! [`ActionDescriptor`]s produced by [`generate_action_descriptors`] instead
//! of the HUD hard-coding a seven-button list.
//!
//! [`generate_action_descriptors`] is the *one* generator the issue requires:
//! it walks [`ALL_ACTIONS`] (the eight current [`CombatAction`] variants) and
//! builds one descriptor per action, deriving every state-dependent field —
//! legality, cost, chance, the disabled reason — by calling into the
//! existing engine/HUD rules ([`CombatAction::stamina_cost`],
//! [`in_melee_reach`] over the derived world-unit separation (#159),
//! [`stats::hit_percent`], [`action_disabled_reason`]) rather than forking
//! them. [`action_enabled`] itself is now defined *in terms of*
//! [`action_disabled_reason`] so there is exactly one source of truth for
//! "can this action run right now."
//!
//! ## Extensibility (#189's acceptance criterion)
//!
//! [`ExtraDescriptors`] is a small, always-present (default empty) resource
//! the desktop palette appends after the eight generated descriptors, before
//! building buttons. It is not `cfg(test)`-gated (Bevy system parameters
//! cannot easily be conditionally compiled per-build without duplicating the
//! system), but it costs nothing when empty and no production code ever
//! populates it — see `action_palette`'s own test module for the proof that
//! inserting one entry renders and emits an eighth button without a single
//! edit to the palette's layout code. A later *real* action (#199/#213 —
//! ranged attacks, spells, consumables, taunt/shove) extends
//! [`generate_action_descriptors`] itself (its own real combat semantics
//! belong in the engine, not this test seam).

use crate::character::{Attributes, stats};

use super::effects::{ActionRestriction, ActiveEffects, EffectiveStats};
use super::engine::{
    CombatAction, HEAVY_STRIKE_BASE_HIT, NORMAL_STRIKE_BASE_HIT, QUICK_STRIKE_BASE_HIT,
    REST_RESTORE,
};
use super::position::{CombatSide, MAX_SEPARATION, MIN_SEPARATION, in_melee_reach};
use super::systems::CombatTurn;

pub const EFFECT_MOVEMENT_DISABLED_REASON: &str = "Efect: mișcare blocată.";
pub const EFFECT_STRIKES_DISABLED_REASON: &str = "Efect: lovituri blocate.";

/// Stable, kebab-case identifier for one action descriptor — what
/// registration/lookup keys off of (not the `CombatAction` enum directly, so
/// a future descriptor without a `CombatAction` counterpart could still
/// register), and the exact string [`ActionDescriptor::pictogram_id`]
/// reuses as the contract #122's pictogram art keys off of (e.g. a future
/// `assets/ui/pictograms/<id>.png`).
pub type ActionId = &'static str;

/// The small, closed vocabulary of action categories every descriptor
/// belongs to. Both palettes group by it: desktop's command banner (combat
/// redesign §3) renders one labeled group per category in its own decision
/// order, phone's disclosure strip (#199) one category button per non-empty
/// category in [`CATEGORY_ORDER`]. Future registrations (#199/#213: ranged
/// attacks join `Strikes`; taunt, spells, and consumables join `Special`)
/// land in their declared group automatically; shove reuses `Defense`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ActionCategory {
    /// Damage actions: quick/heavy strike today, ranged attacks later.
    Strikes,
    /// Defensive actions: block and Îmbrâncire (a movement-restricted shove).
    Defense,
    /// Distance-changing actions: step forward/back, leap forward.
    Movement,
    /// Recovery and non-damage utility: rest.
    Utility,
    /// Social action Batjocură; also the existing seam for spells/consumables.
    Special,
    /// Catalog-backed casts, present only for trained casters.
    Spells,
}

/// One resource an action can cost (or restore). Only [`ActionCost::Stamina`]
/// and [`ActionCost::Restore`] are used by the current ten actions
/// (movement costs [`ActionCost::None`] — a position change, not a resource
/// spend); [`ActionCost::Mana`]/[`ActionCost::Item`] exist so a later spell
/// or consumable (#199/#213) can register without extending this enum.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActionCost {
    /// Spends `n` stamina.
    Stamina(i32),
    /// Restores `n` stamina (Rest).
    Restore(i32),
    /// The same Rest action also restores a base-positive actor's mana.
    RestorePools { stamina: i32, mana: i32 },
    /// Spends `n` mana (unused today; reserved for spells).
    Mana(i32),
    /// Spends `n` of a consumable item (unused today; reserved for
    /// consumables).
    Item(i32),
    /// No resource cost — a position change (movement).
    None,
}

impl ActionCost {
    /// The cost line shown under an action button's label — the same text
    /// [`super::hud::cost_label`] produced before #189, now derived from the
    /// structured cost instead of matching on [`CombatAction`] a second
    /// time.
    pub fn display_text(self) -> String {
        match self {
            Self::Stamina(n) => format!("-{n} stamina"),
            Self::Restore(n) => format!("+{n} stamina"),
            Self::RestorePools { stamina, mana } => format!("+{stamina} stamina · +{mana} mana"),
            Self::Mana(n) => format!("-{n} mana"),
            Self::Item(n) => format!("-{n}"),
            Self::None => "poziție".to_string(),
        }
    }
}

/// View data for one combat action, entirely derived from current
/// duel/fighter/presentation state by [`generate_action_descriptors`]. The
/// desktop palette renders one button per descriptor and reads every visual
/// and behavioral fact (label, cost text, enabled state, disabled reason,
/// emitted intent) from here — it never hard-codes per-action logic.
#[derive(Debug, Clone, PartialEq)]
pub struct ActionDescriptor {
    /// Stable kebab-case id (see [`ActionId`]).
    pub id: ActionId,
    /// The small category vocabulary this action belongs to.
    pub category: ActionCategory,
    /// Romanian button label.
    pub label: &'static str,
    /// String contract for #122's future pictogram art — currently equal to
    /// [`Self::id`] (no art ships in this issue).
    pub pictogram_id: ActionId,
    /// Stamina/mana/item cost (or restore), where applicable.
    pub cost: ActionCost,
    /// Percent chance to hit, for strikes; `None` for actions with no roll
    /// (block, rest, movement).
    pub hit_chance: Option<i32>,
    /// Whether the action is legal at the current duel distance, ignoring
    /// stamina/turn-order (e.g. a melee strike out of reach, or a movement
    /// action already at its distance bound).
    pub position_legal: bool,
    /// Whether selecting this action right now would actually emit a
    /// command — the same rule [`action_enabled`] exposes, restated here so
    /// callers never need to re-derive it. `disabled_reason.is_none()` iff
    /// this is `true`.
    pub enabled: bool,
    /// A player-readable, specific Romanian reason the action cannot be
    /// selected right now, or `None` when [`Self::enabled`] is `true`.
    pub disabled_reason: Option<String>,
    /// The existing combat command this descriptor emits when selected —
    /// never a forked/parallel command, always a real [`CombatAction`] the
    /// engine already resolves.
    pub intent: CombatAction,
}

impl ActionDescriptor {
    /// The line an action button shows under its label while enabled (#124):
    /// the hit chance alongside the cost/restore text for the two strikes —
    /// e.g. `"75% · -7 stamina"` — or just [`ActionCost::display_text`] for
    /// every action with no hit roll (block, rest, movement), unchanged from
    /// before #124. `action_palette`'s button-rendering/refresh functions
    /// swap in [`Self::disabled_reason`] instead of this line while the
    /// button is disabled; this method never reads that field.
    pub fn sublabel(&self) -> String {
        match self.hit_chance {
            Some(chance) => format!("{chance}% · {}", self.cost.display_text()),
            None => self.cost.display_text(),
        }
    }
}

/// The eight current combat actions, in the order the palettes render them
/// (combat redesign §3, `docs/combat-redesign-proposal.md`): the strikes
/// lightest-first, then movement in the proposal's StepForward /
/// LeapForward / StepBack order (both advances before the retreat), then
/// block and rest. Within each [`ActionCategory`], grouping consumers keep
/// this relative order.
pub const ALL_ACTIONS: [CombatAction; 10] = [
    CombatAction::QuickStrike,
    CombatAction::NormalStrike,
    CombatAction::HeavyStrike,
    CombatAction::Block,
    CombatAction::Rest,
    CombatAction::StepForward,
    CombatAction::LeapForward,
    CombatAction::StepBack,
    CombatAction::Imbrancire,
    CombatAction::Batjocura,
];

/// Everything [`generate_action_descriptors`] needs to derive every
/// descriptor field, gathered by the ECS glue in `action_palette` from the
/// same components/resources the combat systems already read
/// ([`CombatTurn`], the player's `Stamina`, both fighters' `Attributes`, and
/// [`super::systems::CombatPresentation`]). Kept as a plain, `Copy` struct so
/// descriptor generation stays a pure function, unit-testable without a
/// Bevy `World`.
#[derive(Debug, Clone, Copy)]
pub struct DescriptorContext<'a> {
    pub turn: CombatTurn,
    /// Derived world-unit separation between the two fighters — the
    /// projection of `combat::position::DuelPositions` every reach/movement
    /// legality check reads (#159); never a stored band.
    pub separation: f32,
    /// Whether the player is pinned against their own arena wall with zero
    /// room left to retreat (#160) — the projection of
    /// `combat::position::DuelPositions::is_wall_pinned` `StepBack`'s
    /// legality and disabled reason read, so a corner never silently no-ops
    /// the command instead of disabling it.
    pub player_wall_pinned: bool,
    pub player_stamina: i32,
    pub player_mana: crate::spells::Mana,
    pub player_known: crate::spells::KnownSpells,
    pub player_attributes: Attributes,
    pub enemy_attributes: Attributes,
    pub presentation_busy: bool,
    /// Borrow the sole duel owner. None is only for cosmetic pre-duel spawn
    /// and explicit no-effect pure fixtures, never a second effect store.
    pub effects: Option<&'a super::effects::ActiveEffects>,
}

impl DescriptorContext<'_> {
    /// Real membership is available before duel entities: confirmed hero data,
    /// not a magic-zero placeholder, supplies initial rows/categories.
    pub fn with_caster(
        mut self,
        attributes: Attributes,
        caster: crate::spells::CasterState,
    ) -> Self {
        self.player_attributes = attributes;
        self.player_known = caster.known;
        self.player_mana = crate::spells::Mana {
            current: caster.current_mana,
            max: stats::max_mana(&attributes),
        };
        self
    }

    /// A permissive context for the action bar's very first (cosmetic)
    /// spawn, before [`CombatTurn`] exists: `combat::systems::init_turn`
    /// only inserts it once both fighters are queryable, so
    /// `action_palette::spawn_action_bar` (which runs in the same
    /// `OnEnter(GameState::Fight)` batch as the arena's fighter spawn) has
    /// no real duel state to read yet. This mirrors the pre-#189 HUD
    /// exactly: every button spawned showing its cost line and no
    /// [`crate::menu::DisabledButton`] marker, corrected on the very next
    /// frame once `update_action_buttons` runs with real state (`combat::systems`'s
    /// `Update` schedule chains `init_turn` before every HUD system, so
    /// `CombatTurn` is always present by then). `action_palette` never
    /// renders this context's `enabled`/`disabled_reason` fields at spawn —
    /// only `id`/`category`/`label`/`pictogram_id`/`cost` — so its exact
    /// distance/stamina values are inert placeholders, not a claim about
    /// the real duel.
    pub fn spawn_placeholder() -> Self {
        Self {
            turn: CombatTurn {
                side: CombatSide::Player,
                over: false,
            },
            separation: MIN_SEPARATION,
            player_wall_pinned: false,
            player_stamina: i32::MAX,
            player_mana: crate::spells::Mana::default(),
            player_known: crate::spells::KnownSpells::default(),
            player_attributes: Attributes::default(),
            enemy_attributes: Attributes::default(),
            presentation_busy: false,
            effects: None,
        }
    }
}

/// Registered descriptor extensions beyond [`ALL_ACTIONS`]. Always present
/// (default empty) via [`super::systems::CombatPlugin`]'s
/// `init_resource::<ExtraDescriptors>()`; see the module docs for why this —
/// not a `cfg(test)` item — is #189's "test-registered" extensibility proof.
#[derive(bevy::prelude::Resource, Debug, Clone, Default)]
pub struct ExtraDescriptors(pub Vec<ActionDescriptor>);

/// The Romanian button label for an action. Unchanged from the pre-#189
/// `hud::action_label`.
pub fn action_label(action: CombatAction) -> &'static str {
    match action {
        CombatAction::QuickStrike => "Lovitură iute",
        CombatAction::NormalStrike => "Lovitură dreaptă",
        CombatAction::HeavyStrike => "Lovitură grea",
        CombatAction::Block => "Apărare",
        CombatAction::Rest => "Odihnă",
        CombatAction::StepForward => "Pas înainte",
        CombatAction::StepBack => "Pas înapoi",
        CombatAction::LeapForward => "Salt înainte",
        CombatAction::Imbrancire => "Îmbrâncire",
        CombatAction::Batjocura => "Batjocură",
        CombatAction::Cast(spell) => spell.definition().name,
    }
}

/// The stamina-cost line under a button label — kept for the pre-#189 call
/// sites/tests; equivalent to `action_cost(action).display_text()`.
pub fn cost_label(action: CombatAction) -> String {
    action_cost(action).display_text()
}

/// The stable kebab-case id for an action — see [`ActionId`].
pub fn action_id(action: CombatAction) -> ActionId {
    match action {
        CombatAction::QuickStrike => "quick-strike",
        CombatAction::NormalStrike => "normal-strike",
        CombatAction::HeavyStrike => "heavy-strike",
        CombatAction::Block => "block",
        CombatAction::Rest => "rest",
        CombatAction::StepForward => "step-forward",
        CombatAction::StepBack => "step-back",
        CombatAction::LeapForward => "leap-forward",
        CombatAction::Imbrancire => "imbrancire",
        CombatAction::Batjocura => "batjocura",
        CombatAction::Cast(spell) => spell.definition().action_id,
    }
}

/// The category an action belongs to — see [`ActionCategory`].
pub fn action_category(action: CombatAction) -> ActionCategory {
    match action {
        CombatAction::QuickStrike | CombatAction::NormalStrike | CombatAction::HeavyStrike => {
            ActionCategory::Strikes
        }
        CombatAction::Block | CombatAction::Imbrancire => ActionCategory::Defense,
        CombatAction::Batjocura => ActionCategory::Special,
        CombatAction::Cast(_) => ActionCategory::Spells,
        CombatAction::Rest => ActionCategory::Utility,
        CombatAction::StepForward | CombatAction::StepBack | CombatAction::LeapForward => {
            ActionCategory::Movement
        }
    }
}

/// The structured cost/restore an action carries — see [`ActionCost`]. Reads
/// [`CombatAction::stamina_cost`] and [`REST_RESTORE`], the engine's own cost
/// table, rather than restating the numbers.
pub fn action_cost(action: CombatAction) -> ActionCost {
    match action {
        CombatAction::QuickStrike
        | CombatAction::NormalStrike
        | CombatAction::HeavyStrike
        | CombatAction::Block
        | CombatAction::Imbrancire
        | CombatAction::Batjocura => ActionCost::Stamina(action.stamina_cost()),
        CombatAction::Rest => ActionCost::Restore(REST_RESTORE),
        CombatAction::Cast(spell) => ActionCost::Mana(spell.definition().mana_cost),
        CombatAction::StepForward | CombatAction::StepBack | CombatAction::LeapForward => {
            ActionCost::None
        }
    }
}

/// Whether `action` is legal at the current world-unit `separation`,
/// ignoring stamina/turn-order — reads
/// [`in_melee_reach`]/[`MIN_SEPARATION`]/[`MAX_SEPARATION`] directly, the
/// same primitives `combat::engine::resolve_action_positioned` itself gates
/// and clamps on, so this can never drift from the resolver's own rules.
/// `wall_pinned` is the projection of
/// [`super::position::DuelPositions::is_wall_pinned`] (#160): a fighter
/// backed into its own corner cannot retreat at all, even under
/// [`MAX_SEPARATION`].
fn position_legal(action: CombatAction, separation: f32, wall_pinned: bool) -> bool {
    match action {
        CombatAction::QuickStrike | CombatAction::NormalStrike | CombatAction::HeavyStrike => {
            in_melee_reach(separation)
        }
        CombatAction::Imbrancire => super::engine::shove_rejection(separation, i32::MAX).is_none(),
        CombatAction::Block
        | CombatAction::Rest
        | CombatAction::Batjocura
        | CombatAction::Cast(_) => true,
        CombatAction::StepForward | CombatAction::LeapForward => separation > MIN_SEPARATION,
        CombatAction::StepBack => separation < MAX_SEPARATION && !wall_pinned,
    }
}

/// Fixed display order for category disclosure (#199's phone palette): every
/// consumer that groups descriptors by [`ActionCategory`] iterates in this
/// order, independent of [`ALL_ACTIONS`]'s own registration order — so
/// reordering or extending that array never reorders the category controls.
pub const CATEGORY_ORDER: [ActionCategory; 6] = [
    ActionCategory::Strikes,
    ActionCategory::Defense,
    ActionCategory::Movement,
    ActionCategory::Utility,
    ActionCategory::Special,
    ActionCategory::Spells,
];

/// The Romanian label for a category's primary control (#199's phone
/// palette). "Special" is spelled identically in Romanian, so no separate
/// translation is needed for the extensibility-only category.
pub fn category_label(category: ActionCategory) -> &'static str {
    match category {
        ActionCategory::Strikes => "Atac",
        ActionCategory::Defense => "Apărare",
        ActionCategory::Movement => "Mișcare",
        ActionCategory::Utility => "Refacere",
        ActionCategory::Special => "Special",
        ActionCategory::Spells => "Vrăji",
    }
}

/// A stable, kebab-case identifier for a category — the wire format
/// [`super::action_palette`]'s review telemetry and the `pressActionCategory`
/// review command (#199) key off of, mirroring how [`ActionId`] already
/// stabilizes individual actions.
pub fn category_id(category: ActionCategory) -> &'static str {
    match category {
        ActionCategory::Strikes => "strikes",
        ActionCategory::Defense => "defense",
        ActionCategory::Movement => "movement",
        ActionCategory::Utility => "utility",
        ActionCategory::Special => "special",
        ActionCategory::Spells => "spells",
    }
}

/// The inverse of [`category_id`], or `None` for an unrecognized string —
/// used to parse the `pressActionCategory` review command's `category` field.
pub fn parse_category_id(id: &str) -> Option<ActionCategory> {
    CATEGORY_ORDER
        .into_iter()
        .find(|&category| category_id(category) == id)
}

/// Groups `descriptors` by [`ActionCategory`], in [`CATEGORY_ORDER`],
/// skipping any category with no member descriptors (so an unregistered
/// category — `Special`, today, until a later real action joins it — never
/// yields an empty group) and preserving each category's descriptors in
/// their original relative order. Pure and descriptor-driven: a category's
/// membership always comes from [`ActionDescriptor::category`], never a
/// separate id-keyed table, so a test-registered descriptor (via
/// [`ExtraDescriptors`]) lands in its declared category automatically.
pub fn group_by_category(
    descriptors: &[ActionDescriptor],
) -> Vec<(ActionCategory, Vec<ActionDescriptor>)> {
    CATEGORY_ORDER
        .into_iter()
        .filter_map(|category| {
            let members: Vec<ActionDescriptor> = descriptors
                .iter()
                .filter(|d| d.category == category)
                .cloned()
                .collect();
            if members.is_empty() {
                None
            } else {
                Some((category, members))
            }
        })
        .collect()
}

/// The percent chance to hit, for strikes — calls
/// [`stats::hit_percent`] with the same base hit constants
/// (`QUICK_STRIKE_BASE_HIT`/`HEAVY_STRIKE_BASE_HIT`)
/// `combat::engine::resolve_action_at_distance` itself rolls against, so the
/// descriptor's number is always the number the engine would actually roll.
/// `None` for actions with no hit roll.
fn hit_chance(action: CombatAction, attacker: &Attributes, defender: &Attributes) -> Option<i32> {
    match action {
        CombatAction::QuickStrike => Some(stats::hit_percent(
            attacker,
            defender,
            QUICK_STRIKE_BASE_HIT,
        )),
        CombatAction::NormalStrike => Some(stats::hit_percent(
            attacker,
            defender,
            NORMAL_STRIKE_BASE_HIT,
        )),
        CombatAction::HeavyStrike => Some(stats::hit_percent(
            attacker,
            defender,
            HEAVY_STRIKE_BASE_HIT,
        )),
        CombatAction::Batjocura => Some(super::engine::taunt_percent(attacker)),
        CombatAction::Block
        | CombatAction::Rest
        | CombatAction::Imbrancire
        | CombatAction::Cast(_) => None,
        CombatAction::StepForward | CombatAction::StepBack | CombatAction::LeapForward => None,
    }
}

/// A player-readable, specific Romanian reason `action` cannot be selected
/// right now, or `None` when it can. [`action_enabled`] is defined in terms
/// of this function's result, so there is exactly one source of truth for
/// action legality — this function *is* the engine-matching rule the
/// pre-#189 `hud::action_enabled` documented, not a second copy of it.
///
/// # Priority rules (#213)
///
/// Every early `return` below is a strict short-circuit: the checks run in
/// this fixed order, and the first one that applies is the *only* reason
/// ever returned, so a disabled action always exposes exactly one sentence
/// even when several conditions would independently disable it (e.g. it is
/// also the enemy's turn *and* the player is out of stamina — the player
/// only ever sees "not your turn").
///
/// 1. **Presentation busy** — a previous action's animation/resolution is
///    still playing. Checked first because it is transient and about to
///    clear on its own; every other reason describes the *next* decision the
///    player will actually face, so this must never be masked by one of
///    them.
/// 2. **Turn over** — the duel has already ended; nothing is ever legal
///    again this fight.
/// 3. **Not your turn** — it is the enemy's turn.
/// 4. **Effect restriction** — only the covered action class, read from the
///    shared owner; never disables Guard/Rest or the other action class.
/// 5. **Per-action legality** (only reached once 1–4 all pass, i.e. it is
///    live and the player's turn):
///    - Strikes ([`CombatAction::QuickStrike`]/[`CombatAction::NormalStrike`]/
///      [`CombatAction::HeavyStrike`]):
///      **reach** (too far to land the strike) before **stamina** (can't
///      afford it) — reach is checked first because it is the more
///      fundamental constraint (no amount of stamina makes an out-of-reach
///      strike legal), matching
///      `combat::engine::resolve_action_at_distance`'s own gating order.
///    - [`CombatAction::Block`]/[`CombatAction::Rest`]: never disabled once
///      1–3 pass (no reach or stamina gate).
///    - Movement ([`CombatAction::StepForward`]/[`CombatAction::StepBack`]/
///      [`CombatAction::LeapForward`]): a single **distance-bound** check
///      (already at the closest/farthest band) — for `StepBack`, **wall
///      pinned** (zero room left against the actor's own arena wall, #160)
///      is checked before the farther **at maximum distance** cap, since
///      the wall is the more fundamental constraint (no amount of
///      separation headroom helps a fighter with literally nowhere left to
///      stand).
///
/// A future action (spell, consumable, ranged attack, taunt/shove) that adds
/// a *new* kind of constraint (e.g. a mana or item-count gate) extends step 5
/// with its own ordered checks inside its `match` arm — steps 1–3 (and every
/// other action's arm) never change, so its reason always composes with the
/// existing priority chain rather than needing a second copy of it.
pub fn action_disabled_reason(
    turn: &CombatTurn,
    separation: f32,
    wall_pinned: bool,
    stamina: i32,
    presentation_busy: bool,
    action: CombatAction,
    effects: Option<&ActiveEffects>,
) -> Option<String> {
    if presentation_busy {
        return Some("Se așteaptă finalizarea acțiunii precedente.".to_string());
    }
    if turn.over {
        return Some("Lupta s-a încheiat.".to_string());
    }
    if turn.side != CombatSide::Player {
        return Some("Nu e rândul tău.".to_string());
    }
    if let Some(restriction) =
        effects.and_then(|effects| action.effect_restriction(effects, CombatSide::Player))
    {
        return Some(
            match restriction {
                ActionRestriction::Movement => EFFECT_MOVEMENT_DISABLED_REASON,
                ActionRestriction::Strikes => EFFECT_STRIKES_DISABLED_REASON,
                ActionRestriction::Taunts => "Efect: batjocură blocată.",
                ActionRestriction::Spells => "Efect: vrăji blocate.",
            }
            .into(),
        );
    }
    match action {
        CombatAction::QuickStrike | CombatAction::NormalStrike | CombatAction::HeavyStrike => {
            if !in_melee_reach(separation) {
                return Some("Prea departe pentru lovitură.".to_string());
            }
            if stamina < action.stamina_cost() {
                return Some(format!(
                    "Stamina insuficientă (nevoie {}).",
                    action.stamina_cost()
                ));
            }
            None
        }
        CombatAction::Imbrancire => {
            use super::engine::{ShoveRejection, shove_rejection};
            shove_rejection(separation, stamina).map(|reason| match reason {
                ShoveRejection::OutOfReach => "Prea departe pentru îmbrâncire.".into(),
                ShoveRejection::OutOfStamina => {
                    format!("Stamina insuficientă (nevoie {}).", action.stamina_cost())
                }
            })
        }
        CombatAction::Batjocura => {
            if stamina < action.stamina_cost() {
                Some(format!(
                    "Stamina insuficientă (nevoie {}).",
                    action.stamina_cost()
                ))
            } else if effects.is_some_and(|owner| {
                super::engine::validate_taunt(stamina, owner, CombatSide::Player).is_err()
            }) {
                Some("Efect: batjocura nu poate fi aplicată.".into())
            } else {
                None
            }
        }
        // Casting needs the actor's knowledge/mana context, supplied by the
        // descriptor generator rather than this legacy stamina-only interface.
        CombatAction::Cast(_) => Some("Stare de vrăji indisponibilă.".into()),
        CombatAction::Block | CombatAction::Rest => None,
        CombatAction::StepForward | CombatAction::LeapForward => {
            if separation <= MIN_SEPARATION {
                Some("Ești deja aproape.".to_string())
            } else {
                None
            }
        }
        CombatAction::StepBack => {
            if wall_pinned {
                Some("Ești blocat de perete; nu te mai poți retrage.".to_string())
            } else if separation >= MAX_SEPARATION {
                Some("Ești deja la distanță maximă.".to_string())
            } else {
                None
            }
        }
    }
}

/// Whether an action button is clickable, matching the engine's rules
/// exactly. Equivalent to `action_disabled_reason(..).is_none()` — kept as
/// a separate `bool`-returning function because it reads better at most call
/// sites (and is the pre-#189 `hud::action_enabled`'s exact signature/
/// behavior, so nothing else in the HUD needed to change).
pub fn action_enabled(
    turn: &CombatTurn,
    separation: f32,
    wall_pinned: bool,
    stamina: i32,
    presentation_busy: bool,
    action: CombatAction,
    effects: Option<&ActiveEffects>,
) -> bool {
    action_disabled_reason(
        turn,
        separation,
        wall_pinned,
        stamina,
        presentation_busy,
        action,
        effects,
    )
    .is_none()
}

/// Builds one descriptor for `action` from `ctx` — every field derived by
/// calling into the functions above, never re-implemented inline.
fn descriptor_for(
    action: CombatAction,
    ctx: &DescriptorContext,
    base_magic: u32,
) -> ActionDescriptor {
    let legacy_reason = action_disabled_reason(
        &ctx.turn,
        ctx.separation,
        ctx.player_wall_pinned,
        ctx.player_stamina,
        ctx.presentation_busy,
        action,
        ctx.effects,
    );
    let disabled_reason = if let CombatAction::Cast(spell) = action {
        // Reuse the existing busy/end/turn gates without the legacy function's
        // conservative rejection of calls that lack caster context.
        action_disabled_reason(
            &ctx.turn,
            ctx.separation,
            ctx.player_wall_pinned,
            ctx.player_stamina,
            ctx.presentation_busy,
            CombatAction::Rest,
            ctx.effects,
        )
        .or_else(|| {
            crate::spells::validate_cast(
                spell,
                crate::spells::CastContext {
                    live: !ctx.turn.over,
                    base_magic,
                    effective_magic: ctx.player_attributes.magie,
                    mana: ctx.player_mana,
                    known: ctx.player_known,
                    restricted: ctx.effects.is_some_and(|effects| {
                        effects.is_restricted(CombatSide::Player, ActionRestriction::Spells)
                    }),
                },
            )
            .err()
            .map(|reason| reason.reason(spell))
        })
    } else {
        legacy_reason
    };
    let id = action_id(action);
    ActionDescriptor {
        id,
        category: action_category(action),
        label: action_label(action),
        pictogram_id: id,
        cost: if action == CombatAction::Rest && base_magic > 0 {
            ActionCost::RestorePools {
                stamina: REST_RESTORE,
                mana: crate::spells::MANA_REST_RESTORE,
            }
        } else {
            action_cost(action)
        },
        hit_chance: hit_chance(action, &ctx.player_attributes, &ctx.enemy_attributes).map(
            |chance| {
                if matches!(
                    action,
                    CombatAction::QuickStrike
                        | CombatAction::NormalStrike
                        | CombatAction::HeavyStrike
                ) {
                    ctx.effects.map_or(chance, |owner| {
                        owner.modified_hit_percent(CombatSide::Player, chance)
                    })
                } else {
                    chance
                }
            },
        ),
        position_legal: position_legal(action, ctx.separation, ctx.player_wall_pinned),
        enabled: disabled_reason.is_none(),
        disabled_reason,
        intent: action,
    }
}

/// The one descriptor generator #189 requires: produces all ten current
/// actions' descriptors from `ctx`, deriving legality/cost/chance from the
/// existing engine/HUD rules. `action_palette` appends
/// [`ExtraDescriptors`] after this — registering a later real action means
/// adding it to [`ALL_ACTIONS`] (and the small per-action match arms above),
/// never touching `action_palette`'s rendering code.
pub fn generate_action_descriptors(ctx: &DescriptorContext<'_>) -> Vec<ActionDescriptor> {
    let mut projected = *ctx;
    if let Some(effects) = ctx.effects {
        projected.player_attributes = effects
            .effective_stats(
                CombatSide::Player,
                EffectiveStats {
                    attributes: ctx.player_attributes,
                    damage_bonus: 0,
                    armor: 0,
                },
            )
            .attributes;
        projected.enemy_attributes = effects
            .effective_stats(
                CombatSide::Enemy,
                EffectiveStats {
                    attributes: ctx.enemy_attributes,
                    damage_bonus: 0,
                    armor: 0,
                },
            )
            .attributes;
    }
    ALL_ACTIONS
        .into_iter()
        .chain(
            ctx.player_known
                .ids()
                .filter(|_| ctx.player_attributes.magie > 0)
                .map(CombatAction::Cast),
        )
        .map(|action| descriptor_for(action, &projected, ctx.player_attributes.magie))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::character::stats::{HIT_PERCENT_MAX, HIT_PERCENT_MIN};

    const PLAYER_TURN: CombatTurn = CombatTurn {
        side: CombatSide::Player,
        over: false,
    };

    /// The old `CLOSE`/`FAR` bands' world-unit separations, for legality
    /// cases.
    const CLOSE: f32 = MIN_SEPARATION;
    const FAR: f32 = MAX_SEPARATION;

    fn ctx(turn: CombatTurn, stamina: i32) -> DescriptorContext<'static> {
        ctx_at(turn, CLOSE, stamina)
    }

    fn ctx_at(turn: CombatTurn, separation: f32, stamina: i32) -> DescriptorContext<'static> {
        ctx_at_wall(turn, separation, false, stamina)
    }

    fn ctx_at_wall(
        turn: CombatTurn,
        separation: f32,
        wall_pinned: bool,
        stamina: i32,
    ) -> DescriptorContext<'static> {
        DescriptorContext {
            turn,
            separation,
            player_wall_pinned: wall_pinned,
            player_stamina: stamina,
            player_mana: crate::spells::Mana::default(),
            player_known: crate::spells::KnownSpells::default(),
            player_attributes: Attributes {
                putere: 4,
                agilitate: 2,
                vitalitate: 4,
                noroc: 3,
                atac: 1,
                aparare: 2,
                carisma: 1,
                magie: 0,
            },
            enemy_attributes: Attributes {
                putere: 2,
                agilitate: 2,
                vitalitate: 2,
                noroc: 1,
                atac: 2,
                aparare: 1,
                carisma: 1,
                magie: 1,
            },
            presentation_busy: false,
            effects: None,
        }
    }

    #[test]
    fn effect_projection_uses_attacker_and_defender_without_changing_base() {
        use super::super::effect_adapters::fixtures::{FIGHT_BUFF, FIGHT_DEBUFF};
        use super::super::effects::ActiveEffects;
        let base = ctx(PLAYER_TURN, 50);
        let mut effects = ActiveEffects::default();
        effects
            .apply(FIGHT_BUFF, CombatSide::Player, CombatSide::Player)
            .unwrap();
        effects
            .apply(FIGHT_DEBUFF, CombatSide::Player, CombatSide::Enemy)
            .unwrap();
        let before = effects.clone();
        let actual = generate_action_descriptors(&DescriptorContext {
            effects: Some(&effects),
            ..base
        });
        let mut projected = base;
        projected.player_attributes.atac += 2;
        projected.enemy_attributes.aparare -= 1;
        let expected = generate_action_descriptors(&projected);
        assert_eq!(
            actual, expected,
            "descriptors must use both effective attribute projections"
        );
        assert_ne!(
            actual[0].hit_chance,
            generate_action_descriptors(&base)[0].hit_chance
        );
        assert_eq!(effects, before);
    }

    #[test]
    fn effect_movement_lock_disables_only_movement_descriptors() {
        use super::super::effect_adapters::fixtures::FIGHT_DEBUFF;
        use super::super::effects::ActiveEffects;
        let base = ctx(PLAYER_TURN, 50);
        let mut effects = ActiveEffects::default();
        effects
            .apply(FIGHT_DEBUFF, CombatSide::Enemy, CombatSide::Player)
            .unwrap();
        let before = effects.clone();
        let baseline = generate_action_descriptors(&base);
        let actual = generate_action_descriptors(&DescriptorContext {
            effects: Some(&effects),
            ..base
        });
        for (descriptor, unchanged) in actual.iter().zip(&baseline) {
            if matches!(
                descriptor.intent,
                CombatAction::StepForward
                    | CombatAction::StepBack
                    | CombatAction::LeapForward
                    | CombatAction::Imbrancire
            ) {
                assert!(
                    !descriptor.enabled,
                    "{} must respect movement lock",
                    descriptor.id
                );
                assert_eq!(
                    descriptor.disabled_reason.as_deref(),
                    Some(EFFECT_MOVEMENT_DISABLED_REASON)
                );
            } else {
                assert_eq!(descriptor, unchanged, "unrelated actions remain unchanged");
            }
        }
        assert_eq!(effects, before);
    }

    #[test]
    fn effect_reasons_follow_global_priority_before_position_and_stamina() {
        use super::super::effect_adapters::fixtures::FIGHT_DEBUFF;
        use super::super::effects::{EffectDefinition, EffectId};
        let mut effects = ActiveEffects::default();
        effects
            .apply(FIGHT_DEBUFF, CombatSide::Enemy, CombatSide::Player)
            .unwrap();
        effects
            .apply(
                EffectDefinition {
                    id: EffectId("fixture-strike-lock"),
                    restrictions: &[ActionRestriction::Strikes],
                    ..FIGHT_DEBUFF
                },
                CombatSide::Enemy,
                CombatSide::Player,
            )
            .unwrap();
        for (action, expected) in [
            (CombatAction::StepBack, EFFECT_MOVEMENT_DISABLED_REASON),
            (CombatAction::QuickStrike, EFFECT_STRIKES_DISABLED_REASON),
        ] {
            let reason = |turn: CombatTurn, busy| {
                action_disabled_reason(&turn, FAR, true, 0, busy, action, Some(&effects))
            };
            assert_eq!(
                reason(
                    CombatTurn {
                        over: true,
                        side: CombatSide::Enemy
                    },
                    true
                )
                .as_deref(),
                Some("Se așteaptă finalizarea acțiunii precedente.")
            );
            assert_eq!(
                reason(
                    CombatTurn {
                        over: true,
                        side: CombatSide::Enemy
                    },
                    false
                )
                .as_deref(),
                Some("Lupta s-a încheiat.")
            );
            assert_eq!(
                reason(
                    CombatTurn {
                        over: false,
                        side: CombatSide::Enemy
                    },
                    false
                )
                .as_deref(),
                Some("Nu e rândul tău.")
            );
            assert_eq!(reason(PLAYER_TURN, false).as_deref(), Some(expected));
            assert!(!action_enabled(
                &PLAYER_TURN,
                FAR,
                true,
                0,
                false,
                action,
                Some(&effects)
            ));
        }
        for action in [CombatAction::Block, CombatAction::Rest] {
            assert!(
                action_enabled(&PLAYER_TURN, FAR, true, 0, false, action, Some(&effects)),
                "neither restriction covers Guard/Rest"
            );
        }
    }

    #[test]
    fn modifiers_without_descriptor_fields_leave_descriptors_unchanged() {
        use super::super::effect_adapters::fixtures::FIGHT_BUFF;
        use super::super::effects::{EffectDefinition, EffectId, Stat, StatModifier};
        let mut effects = ActiveEffects::default();
        let definition = EffectDefinition {
            id: EffectId("fixture-unrelated-modifiers"),
            modifiers: &[
                StatModifier {
                    stat: Stat::DamageBonus,
                    amount: 7,
                },
                StatModifier {
                    stat: Stat::Armor,
                    amount: 3,
                },
            ],
            ..FIGHT_BUFF
        };
        effects
            .apply(definition, CombatSide::Player, CombatSide::Player)
            .unwrap();
        effects
            .apply(definition, CombatSide::Enemy, CombatSide::Enemy)
            .unwrap();
        let before = effects.clone();
        let base = ctx(PLAYER_TURN, 50);
        assert_eq!(
            generate_action_descriptors(&DescriptorContext {
                effects: Some(&effects),
                ..base
            }),
            generate_action_descriptors(&base),
            "flat damage/armour are not hit-chance, cost, position or availability modifiers"
        );
        assert_eq!(effects, before);
    }

    // --- id / category / label / pictogram coverage ---

    #[test]
    fn every_action_has_a_unique_stable_id() {
        let ids: Vec<ActionId> = ALL_ACTIONS.iter().map(|&a| action_id(a)).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len(), "every action id must be unique");
        for id in ids {
            assert!(
                id.chars().all(|c| c.is_ascii_lowercase() || c == '-'),
                "{id} must be kebab-case ascii"
            );
        }
    }

    #[test]
    fn taunt_is_registered_through_the_canonical_descriptor_generator() {
        let descriptors = generate_action_descriptors(&ctx(PLAYER_TURN, 50));
        let taunt = descriptors.iter().find(|d| d.id == "batjocura");
        assert!(taunt.is_some(), "canonical Batjocură descriptor is missing");
    }

    #[test]
    fn generate_action_descriptors_produces_all_ten_current_actions() {
        let descriptors = generate_action_descriptors(&ctx(PLAYER_TURN, 50));
        assert_eq!(descriptors.len(), 10);
        for action in ALL_ACTIONS {
            assert!(
                descriptors.iter().any(|d| d.intent == action),
                "{action:?} must be produced by the one generator"
            );
        }
    }

    #[test]
    fn pictogram_id_equals_the_stable_id_for_every_action() {
        for descriptor in generate_action_descriptors(&ctx(PLAYER_TURN, 50)) {
            assert_eq!(descriptor.pictogram_id, descriptor.id);
        }
    }

    #[test]
    fn shove_descriptor_is_defense_but_shares_movement_legality_without_hit_roll() {
        let descriptor = descriptor_for(CombatAction::Imbrancire, &ctx(PLAYER_TURN, 8), 0);
        assert_eq!(descriptor.id, "imbrancire");
        assert_eq!(descriptor.pictogram_id, descriptor.id);
        assert_eq!(descriptor.label, "Îmbrâncire");
        assert_eq!(descriptor.category, ActionCategory::Defense);
        assert_eq!(descriptor.cost, ActionCost::Stamina(8));
        assert_eq!(descriptor.sublabel(), "-8 stamina");
        assert_eq!(descriptor.hit_chance, None);
        assert!(descriptor.enabled && descriptor.position_legal);
        fn reason(gap: f32, stamina: i32, effects: Option<&ActiveEffects>) -> Option<String> {
            action_disabled_reason(
                &PLAYER_TURN,
                gap,
                false,
                stamina,
                false,
                CombatAction::Imbrancire,
                effects,
            )
        }
        assert_eq!(
            reason(140.001, 7, None).as_deref(),
            Some("Prea departe pentru îmbrâncire.")
        );
        assert_eq!(
            reason(140.0, 7, None).as_deref(),
            Some("Stamina insuficientă (nevoie 8).")
        );
        assert_eq!(reason(140.0, 8, None), None);
        assert_eq!(reason(140.0, 9, None), None);
        let mut effects = ActiveEffects::default();
        let definition = super::super::effects::EffectDefinition {
            id: super::super::effects::EffectId("shove-descriptor-strike-lock"),
            restrictions: &[ActionRestriction::Strikes],
            ..super::super::effects::GUARD
        };
        effects
            .apply(definition, CombatSide::Enemy, CombatSide::Player)
            .unwrap();
        assert_eq!(
            reason(140.0, 8, Some(&effects)),
            None,
            "strikes-only lock is not positional lock"
        );
        effects
            .apply(
                super::super::effect_adapters::fixtures::FIGHT_DEBUFF,
                CombatSide::Enemy,
                CombatSide::Player,
            )
            .unwrap();
        assert_eq!(
            reason(140.001, 7, Some(&effects)).as_deref(),
            Some(EFFECT_MOVEMENT_DISABLED_REASON)
        );
    }

    #[test]
    fn categories_match_the_documented_vocabulary() {
        let cases = [
            (CombatAction::QuickStrike, ActionCategory::Strikes),
            (CombatAction::NormalStrike, ActionCategory::Strikes),
            (CombatAction::HeavyStrike, ActionCategory::Strikes),
            (CombatAction::Block, ActionCategory::Defense),
            (CombatAction::Imbrancire, ActionCategory::Defense),
            (CombatAction::Rest, ActionCategory::Utility),
            (CombatAction::StepForward, ActionCategory::Movement),
            (CombatAction::StepBack, ActionCategory::Movement),
            (CombatAction::LeapForward, ActionCategory::Movement),
        ];
        for (action, expected) in cases {
            assert_eq!(action_category(action), expected, "{action:?}");
        }
    }

    // --- labels / cost text (pre-#189 hud tests, moved here) ---

    #[test]
    fn buttons_carry_romanian_labels_and_stamina_costs() {
        assert_eq!(action_label(CombatAction::QuickStrike), "Lovitură iute");
        assert_eq!(action_label(CombatAction::NormalStrike), "Lovitură dreaptă");
        assert_eq!(action_label(CombatAction::HeavyStrike), "Lovitură grea");
        assert_eq!(action_label(CombatAction::Block), "Apărare");
        assert_eq!(action_label(CombatAction::Rest), "Odihnă");
        assert_eq!(action_label(CombatAction::StepForward), "Pas înainte");
        assert_eq!(action_label(CombatAction::StepBack), "Pas înapoi");
        assert_eq!(action_label(CombatAction::LeapForward), "Salt înainte");
        assert_eq!(cost_label(CombatAction::QuickStrike), "-7 stamina");
        assert_eq!(cost_label(CombatAction::NormalStrike), "-9 stamina");
        assert_eq!(cost_label(CombatAction::HeavyStrike), "-11 stamina");
        assert_eq!(cost_label(CombatAction::Block), "-3 stamina");
        assert_eq!(cost_label(CombatAction::Rest), "+20 stamina");
        assert_eq!(cost_label(CombatAction::StepForward), "poziție");
        assert_eq!(cost_label(CombatAction::StepBack), "poziție");
        assert_eq!(cost_label(CombatAction::LeapForward), "poziție");
    }

    #[test]
    fn action_cost_matches_the_engine_stamina_table() {
        assert_eq!(
            action_cost(CombatAction::QuickStrike),
            ActionCost::Stamina(CombatAction::QuickStrike.stamina_cost())
        );
        assert_eq!(
            action_cost(CombatAction::NormalStrike),
            ActionCost::Stamina(CombatAction::NormalStrike.stamina_cost())
        );
        assert_eq!(
            action_cost(CombatAction::HeavyStrike),
            ActionCost::Stamina(CombatAction::HeavyStrike.stamina_cost())
        );
        assert_eq!(
            action_cost(CombatAction::Block),
            ActionCost::Stamina(CombatAction::Block.stamina_cost())
        );
        assert_eq!(
            action_cost(CombatAction::Rest),
            ActionCost::Restore(REST_RESTORE)
        );
        for movement in [
            CombatAction::StepForward,
            CombatAction::StepBack,
            CombatAction::LeapForward,
        ] {
            assert_eq!(action_cost(movement), ActionCost::None, "{movement:?}");
        }
    }

    // --- action_enabled / action_disabled_reason (pre-#189 hud test, moved
    // and extended with reason coverage) ---

    #[test]
    fn action_enabled_matches_the_engine_rules() {
        use CombatAction::*;
        let enemy_turn = CombatTurn {
            side: CombatSide::Enemy,
            ..PLAYER_TURN
        };
        let over = CombatTurn {
            over: true,
            ..PLAYER_TURN
        };
        let cases = [
            (
                PLAYER_TURN,
                CLOSE,
                50,
                QuickStrike,
                true,
                "affordable on my turn",
            ),
            (enemy_turn, CLOSE, 50, QuickStrike, false, "not my turn"),
            (over, CLOSE, 50, QuickStrike, false, "duel is over"),
            (
                PLAYER_TURN,
                FAR,
                50,
                QuickStrike,
                false,
                "too far for quick strike",
            ),
            (
                PLAYER_TURN,
                CLOSE,
                QuickStrike.stamina_cost() - 1,
                QuickStrike,
                false,
                "below the quick cost",
            ),
            (
                PLAYER_TURN,
                CLOSE,
                QuickStrike.stamina_cost(),
                QuickStrike,
                true,
                "exactly the quick cost",
            ),
            (
                PLAYER_TURN,
                FAR,
                50,
                NormalStrike,
                false,
                "too far for normal strike",
            ),
            (
                PLAYER_TURN,
                CLOSE,
                8,
                NormalStrike,
                false,
                "below the 9 cost",
            ),
            (
                PLAYER_TURN,
                CLOSE,
                9,
                NormalStrike,
                true,
                "exactly the 9 cost",
            ),
            (
                PLAYER_TURN,
                FAR,
                50,
                HeavyStrike,
                false,
                "too far for heavy strike",
            ),
            (
                PLAYER_TURN,
                CLOSE,
                HeavyStrike.stamina_cost() - 1,
                HeavyStrike,
                false,
                "below the heavy cost",
            ),
            (
                PLAYER_TURN,
                CLOSE,
                HeavyStrike.stamina_cost(),
                HeavyStrike,
                true,
                "exactly the heavy cost",
            ),
            (PLAYER_TURN, CLOSE, 0, Block, true, "block never rejects"),
            (PLAYER_TURN, CLOSE, 0, Rest, true, "rest never rejects"),
            (PLAYER_TURN, CLOSE, 0, StepForward, false, "already close"),
            (PLAYER_TURN, CLOSE, 0, StepBack, true, "can open distance"),
            (PLAYER_TURN, FAR, 0, StepForward, true, "can close distance"),
            (
                PLAYER_TURN,
                FAR,
                0,
                StepBack,
                false,
                "already at max distance",
            ),
            (
                PLAYER_TURN,
                FAR,
                0,
                LeapForward,
                true,
                "can leap from range",
            ),
            (over, CLOSE, 0, Rest, false, "nothing after the duel ends"),
        ];
        for (turn, separation, stamina, action, expected, why) in cases {
            assert_eq!(
                action_enabled(&turn, separation, false, stamina, false, action, None),
                expected,
                "{why}"
            );
            assert_eq!(
                action_disabled_reason(&turn, separation, false, stamina, false, action, None)
                    .is_none(),
                expected,
                "disabled_reason must agree with action_enabled: {why}"
            );
        }
        assert!(
            !action_enabled(&PLAYER_TURN, CLOSE, false, 50, true, QuickStrike, None),
            "presentation busy disables otherwise-valid actions"
        );
    }

    #[test]
    fn strike_cost_boundaries_preserve_descriptor_reason_precedence() {
        for action in [
            CombatAction::QuickStrike,
            CombatAction::NormalStrike,
            CombatAction::HeavyStrike,
        ] {
            for offset in [-1, 0, 1] {
                let stamina = action.stamina_cost() + offset;
                assert_eq!(
                    action_disabled_reason(
                        &PLAYER_TURN,
                        CLOSE,
                        false,
                        stamina,
                        false,
                        action,
                        None
                    ),
                    (offset < 0).then(|| format!(
                        "Stamina insuficientă (nevoie {}).",
                        action.stamina_cost()
                    ))
                );
                // Existing presentation priority is position before stamina;
                // the resolver separately retains stamina-before-reach.
                assert_eq!(
                    action_disabled_reason(&PLAYER_TURN, FAR, false, stamina, false, action, None),
                    Some("Prea departe pentru lovitură.".to_owned())
                );
            }
        }
    }

    #[test]
    fn disabled_reasons_are_specific_and_in_romanian() {
        let cases = [
            (
                PLAYER_TURN,
                FAR,
                20,
                CombatAction::QuickStrike,
                "Prea departe pentru lovitură.",
            ),
            (
                PLAYER_TURN,
                CLOSE,
                4,
                CombatAction::QuickStrike,
                "Stamina insuficientă (nevoie 7).",
            ),
            (
                PLAYER_TURN,
                CLOSE,
                0,
                CombatAction::StepForward,
                "Ești deja aproape.",
            ),
            (
                PLAYER_TURN,
                FAR,
                0,
                CombatAction::StepBack,
                "Ești deja la distanță maximă.",
            ),
        ];
        for (turn, separation, stamina, action, expected) in cases {
            assert_eq!(
                action_disabled_reason(&turn, separation, false, stamina, false, action, None),
                Some(expected.to_string()),
                "{action:?}"
            );
        }
        assert_eq!(
            action_disabled_reason(
                &PLAYER_TURN,
                CLOSE,
                false,
                50,
                true,
                CombatAction::QuickStrike,
                None,
            ),
            Some("Se așteaptă finalizarea acțiunii precedente.".to_string())
        );
        let enemy_turn = CombatTurn {
            side: CombatSide::Enemy,
            ..PLAYER_TURN
        };
        assert_eq!(
            action_disabled_reason(
                &enemy_turn,
                CLOSE,
                false,
                50,
                false,
                CombatAction::QuickStrike,
                None,
            ),
            Some("Nu e rândul tău.".to_string())
        );
        let over = CombatTurn {
            over: true,
            ..PLAYER_TURN
        };
        assert_eq!(
            action_disabled_reason(&over, CLOSE, false, 50, false, CombatAction::Rest, None),
            Some("Lupta s-a încheiat.".to_string())
        );
    }

    /// #213's documented priority chain: when multiple conditions would
    /// independently disable an action, exactly one reason is ever returned,
    /// and it is always the highest-priority one — presentation-busy beats
    /// turn-over beats not-your-turn beats the per-action reach/stamina
    /// checks, and within a strike's own check, reach beats stamina.
    #[test]
    fn disabled_reason_priority_picks_exactly_one_highest_priority_cause() {
        let enemy_turn_over = CombatTurn {
            side: CombatSide::Enemy,
            over: true,
        };
        // Presentation-busy outranks every turn/reach/stamina condition,
        // even when all of them also apply (out of reach, out of stamina).
        assert_eq!(
            action_disabled_reason(
                &enemy_turn_over,
                FAR,
                false,
                0,
                true,
                CombatAction::QuickStrike,
                None,
            ),
            Some("Se așteaptă finalizarea acțiunii precedente.".to_string()),
            "presentation-busy must win over every other simultaneous cause"
        );

        // With presentation clear, turn-over outranks not-your-turn and
        // reach/stamina.
        assert_eq!(
            action_disabled_reason(
                &enemy_turn_over,
                FAR,
                false,
                0,
                false,
                CombatAction::QuickStrike,
                None,
            ),
            Some("Lupta s-a încheiat.".to_string()),
            "turn-over must win over not-your-turn and reach/stamina"
        );

        let enemy_turn = CombatTurn {
            side: CombatSide::Enemy,
            ..PLAYER_TURN
        };
        // With the duel still live, not-your-turn outranks reach/stamina.
        assert_eq!(
            action_disabled_reason(
                &enemy_turn,
                FAR,
                false,
                0,
                false,
                CombatAction::QuickStrike,
                None
            ),
            Some("Nu e rândul tău.".to_string()),
            "not-your-turn must win over reach/stamina"
        );

        // On the player's live turn, out of reach *and* out of stamina:
        // reach is checked first.
        assert_eq!(
            action_disabled_reason(
                &PLAYER_TURN,
                FAR,
                false,
                0,
                false,
                CombatAction::QuickStrike,
                None,
            ),
            Some("Prea departe pentru lovitură.".to_string()),
            "reach must win over stamina within a strike's own check"
        );
    }

    #[test]
    fn enabled_descriptors_never_carry_a_disabled_reason() {
        for descriptor in generate_action_descriptors(&ctx(PLAYER_TURN, 50)) {
            assert_eq!(
                descriptor.enabled,
                descriptor.disabled_reason.is_none(),
                "{}",
                descriptor.id
            );
        }
    }

    // --- position legality ---

    #[test]
    fn position_legal_matches_separation_gated_actions() {
        assert!(position_legal(CombatAction::QuickStrike, CLOSE, false));
        assert!(!position_legal(CombatAction::QuickStrike, FAR, false));
        assert!(position_legal(CombatAction::NormalStrike, CLOSE, false));
        assert!(!position_legal(CombatAction::NormalStrike, FAR, false));
        assert!(position_legal(CombatAction::HeavyStrike, CLOSE, false));
        assert!(!position_legal(CombatAction::HeavyStrike, FAR, false));
        assert!(position_legal(CombatAction::Block, FAR, false));
        assert!(position_legal(CombatAction::Rest, FAR, false));
        assert!(!position_legal(CombatAction::StepForward, CLOSE, false));
        assert!(position_legal(CombatAction::StepForward, FAR, false));
        assert!(!position_legal(CombatAction::LeapForward, CLOSE, false));
        assert!(position_legal(CombatAction::LeapForward, FAR, false));
        assert!(position_legal(CombatAction::StepBack, CLOSE, false));
        assert!(!position_legal(CombatAction::StepBack, FAR, false));
    }

    /// #160's acceptance criterion: a pinned fighter cannot emit a retreat
    /// command at all, even at a separation well under the `MAX_SEPARATION`
    /// cap that would otherwise leave `StepBack` legal.
    #[test]
    fn wall_pinned_disables_step_back_with_its_own_reason_regardless_of_separation() {
        assert!(!position_legal(CombatAction::StepBack, CLOSE, true));
        assert_eq!(
            action_disabled_reason(
                &PLAYER_TURN,
                CLOSE,
                true,
                50,
                false,
                CombatAction::StepBack,
                None
            ),
            Some("Ești blocat de perete; nu te mai poți retrage.".to_string())
        );
        // The wall-pinned reason wins over the separation-cap reason when
        // both apply simultaneously (the more fundamental constraint,
        // matching `action_disabled_reason`'s documented priority order).
        assert_eq!(
            action_disabled_reason(
                &PLAYER_TURN,
                FAR,
                true,
                50,
                false,
                CombatAction::StepBack,
                None
            ),
            Some("Ești blocat de perete; nu te mai poți retrage.".to_string())
        );
        for descriptor in generate_action_descriptors(&ctx_at_wall(PLAYER_TURN, CLOSE, true, 50)) {
            if descriptor.intent == CombatAction::StepBack {
                assert!(!descriptor.enabled);
                assert_eq!(
                    descriptor.disabled_reason,
                    Some("Ești blocat de perete; nu te mai poți retrage.".to_string())
                );
            }
        }
    }

    #[test]
    fn descriptor_position_legal_field_matches_the_free_function() {
        use crate::combat::position::STEP_DISTANCE;
        for separation in [CLOSE, CLOSE + STEP_DISTANCE, FAR] {
            for descriptor in generate_action_descriptors(&ctx_at(PLAYER_TURN, separation, 50)) {
                assert_eq!(
                    descriptor.position_legal,
                    position_legal(descriptor.intent, separation, false),
                    "{} at separation {separation}",
                    descriptor.id
                );
            }
        }
    }

    // --- hit chance ---

    #[test]
    fn strikes_carry_a_hit_chance_matching_the_engine_stats_formula() {
        let attacker = Attributes {
            putere: 4,
            agilitate: 2,
            vitalitate: 4,
            noroc: 3,
            atac: 5,
            aparare: 2,
            carisma: 1,
            magie: 0,
        };
        let defender = Attributes {
            putere: 2,
            agilitate: 2,
            vitalitate: 2,
            noroc: 1,
            atac: 2,
            aparare: 2,
            carisma: 1,
            magie: 1,
        };
        assert_eq!(
            hit_chance(CombatAction::QuickStrike, &attacker, &defender),
            Some(stats::hit_percent(
                &attacker,
                &defender,
                QUICK_STRIKE_BASE_HIT
            ))
        );
        assert_eq!(
            hit_chance(CombatAction::NormalStrike, &attacker, &defender),
            Some(stats::hit_percent(
                &attacker,
                &defender,
                NORMAL_STRIKE_BASE_HIT
            ))
        );
        assert_eq!(
            hit_chance(CombatAction::HeavyStrike, &attacker, &defender),
            Some(stats::hit_percent(
                &attacker,
                &defender,
                HEAVY_STRIKE_BASE_HIT
            ))
        );
    }

    #[test]
    fn non_strikes_carry_no_hit_chance() {
        for action in [
            CombatAction::Block,
            CombatAction::Rest,
            CombatAction::StepForward,
            CombatAction::StepBack,
            CombatAction::LeapForward,
        ] {
            let descriptor = descriptor_for(action, &ctx(PLAYER_TURN, 50), 0);
            assert_eq!(descriptor.hit_chance, None, "{action:?}");
        }
    }

    // --- sub-label (#124: hit chance alongside the cost line) ---

    #[test]
    fn strike_sublabels_show_the_hit_chance_alongside_the_cost() {
        let descriptors = generate_action_descriptors(&ctx(PLAYER_TURN, 50));
        let quick = descriptors
            .iter()
            .find(|d| d.intent == CombatAction::QuickStrike)
            .expect("quick strike descriptor exists");
        let expected_quick = quick.hit_chance.expect("quick strike carries a hit chance");
        assert_eq!(quick.sublabel(), format!("{expected_quick}% · -7 stamina"));

        let normal = descriptors
            .iter()
            .find(|d| d.intent == CombatAction::NormalStrike)
            .expect("normal strike descriptor exists");
        let expected_normal = normal
            .hit_chance
            .expect("normal strike carries a hit chance");
        assert_eq!(
            normal.sublabel(),
            format!("{expected_normal}% · -9 stamina")
        );

        let heavy = descriptors
            .iter()
            .find(|d| d.intent == CombatAction::HeavyStrike)
            .expect("heavy strike descriptor exists");
        let expected_heavy = heavy.hit_chance.expect("heavy strike carries a hit chance");
        assert_eq!(heavy.sublabel(), format!("{expected_heavy}% · -11 stamina"));
    }

    #[test]
    fn non_strike_sublabels_show_no_percent_sign() {
        for action in [
            CombatAction::Block,
            CombatAction::Rest,
            CombatAction::StepForward,
            CombatAction::StepBack,
            CombatAction::LeapForward,
        ] {
            let descriptor = descriptor_for(action, &ctx(PLAYER_TURN, 50), 0);
            assert!(
                !descriptor.sublabel().contains('%'),
                "{action:?} sub-label {:?} must not show a percent",
                descriptor.sublabel()
            );
        }
        // Non-strike sub-labels are exactly the cost line, unchanged.
        assert_eq!(
            descriptor_for(CombatAction::Block, &ctx(PLAYER_TURN, 50), 0).sublabel(),
            "-3 stamina"
        );
        assert_eq!(
            descriptor_for(CombatAction::Rest, &ctx(PLAYER_TURN, 50), 0).sublabel(),
            "+20 stamina"
        );
    }

    #[test]
    fn hit_chance_is_clamped_to_the_engine_bounds() {
        let attacker = Attributes {
            noroc: 100,
            ..Attributes::default()
        };
        let defender = Attributes {
            aparare: 100,
            ..Attributes::default()
        };
        let descriptor = descriptor_for(
            CombatAction::QuickStrike,
            &ctx(PLAYER_TURN, 50).with_attrs(attacker, defender),
            0,
        );
        let chance = descriptor.hit_chance.expect("strikes carry a hit chance");
        assert!((HIT_PERCENT_MIN..=HIT_PERCENT_MAX).contains(&chance));
    }

    impl DescriptorContext<'_> {
        fn with_attrs(mut self, player: Attributes, enemy: Attributes) -> Self {
            self.player_attributes = player;
            self.enemy_attributes = enemy;
            self
        }
    }

    // --- extensibility seam ---

    #[test]
    fn extra_descriptors_resource_defaults_to_empty() {
        assert_eq!(ExtraDescriptors::default().0.len(), 0);
    }

    // --- category grouping (#199's phone palette) ---

    #[test]
    fn category_id_round_trips_through_parse_category_id() {
        for category in CATEGORY_ORDER {
            assert_eq!(parse_category_id(category_id(category)), Some(category));
        }
        assert_eq!(parse_category_id("not-a-category"), None);
    }

    #[test]
    fn category_ids_are_unique_kebab_case() {
        let ids: Vec<&str> = CATEGORY_ORDER.iter().map(|&c| category_id(c)).collect();
        let mut sorted = ids.clone();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), ids.len(), "every category id must be unique");
        for id in ids {
            assert!(
                id.chars().all(|c| c.is_ascii_lowercase() || c == '-'),
                "{id} must be kebab-case ascii"
            );
        }
    }

    #[test]
    fn group_by_category_yields_five_groups_for_the_ten_real_actions() {
        let descriptors = generate_action_descriptors(&ctx(PLAYER_TURN, 50));
        let groups = group_by_category(&descriptors);
        assert!(
            groups.len() == 5,
            "ten registered actions must span all five generic category controls, got {}",
            groups.len()
        );
        assert_eq!(
            groups
                .iter()
                .map(|(_, members)| members.len())
                .sum::<usize>(),
            10,
            "every descriptor must land in exactly one group"
        );
    }

    #[test]
    fn group_by_category_matches_the_documented_membership() {
        let descriptors = generate_action_descriptors(&ctx(PLAYER_TURN, 50));
        let groups = group_by_category(&descriptors);
        let sizes: Vec<(ActionCategory, usize)> = groups
            .iter()
            .map(|(category, members)| (*category, members.len()))
            .collect();
        assert_eq!(
            sizes,
            vec![
                (ActionCategory::Strikes, 3),
                (ActionCategory::Defense, 2),
                (ActionCategory::Movement, 3),
                (ActionCategory::Utility, 1),
                (ActionCategory::Special, 1),
            ],
            "groups must appear in CATEGORY_ORDER, including registered Special"
        );
    }

    #[test]
    fn group_by_category_follows_category_order_regardless_of_descriptor_order() {
        let mut descriptors = generate_action_descriptors(&ctx(PLAYER_TURN, 50));
        descriptors.reverse();
        let groups = group_by_category(&descriptors);
        let order: Vec<ActionCategory> = groups.iter().map(|(c, _)| *c).collect();
        assert_eq!(
            order,
            vec![
                ActionCategory::Strikes,
                ActionCategory::Defense,
                ActionCategory::Movement,
                ActionCategory::Utility,
                ActionCategory::Special,
            ]
        );
    }

    /// #199's acceptance criterion: a descriptor registered outside
    /// `ALL_ACTIONS` (the extensibility seam `ExtraDescriptors` uses) still
    /// lands in its declared category automatically, with no special-casing
    /// in `group_by_category` itself.
    #[test]
    fn a_test_registered_descriptor_lands_in_its_declared_category_automatically() {
        let mut descriptors = generate_action_descriptors(&ctx(PLAYER_TURN, 50));
        descriptors.push(ActionDescriptor {
            id: "test-extra-action",
            category: ActionCategory::Special,
            label: "Acțiune de test",
            pictogram_id: "test-extra-action",
            cost: ActionCost::None,
            hit_chance: None,
            position_legal: true,
            enabled: true,
            disabled_reason: None,
            intent: CombatAction::Rest,
        });
        let groups = group_by_category(&descriptors);
        let special = groups
            .iter()
            .find(|(category, _)| *category == ActionCategory::Special)
            .unwrap_or_else(|| panic!("Special group must appear once it has a member"));
        assert_eq!(special.1.len(), 2);
        assert_eq!(special.1[0].id, "batjocura");
        assert_eq!(special.1[1].id, "test-extra-action");
    }

    #[test]
    fn every_category_has_a_non_empty_romanian_label() {
        for category in CATEGORY_ORDER {
            assert!(!category_label(category).is_empty(), "{category:?}");
        }
    }
}
