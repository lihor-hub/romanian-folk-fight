//! The folklore opponent ladder (#20): ten Romanian folklore creatures of
//! escalating difficulty, with a boss every five fights, as plain static
//! data. The arena spawns the current [`LadderProgress`] opponent, the
//! progression flow advances the ladder on victory, and after opponent 10
//! the ladder loops with every attribute total raised by 20% per lap
//! ("Turul 2", "Turul 3", ...).
//!
//! Attribute budgets are enforced by tests: a non-boss opponent of level `L`
//! carries `7 + 5 * L` total attribute points, a boss `7 + 6 * L`. The
//! spreads themselves are data, tuned per creature flavor. #128 widened the
//! budgets from the four-attribute era (`4 + 3 * L` / `4 + 4 * L`) alongside
//! the player's own pools (`creation::FREE_POINTS`,
//! `progression::POINTS_PER_LEVEL`), keeping the opponent-to-player total
//! ratio close to its pre-#128 curve; #149 may retune.

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::character::{
    AttributeKind, Attributes, BodyRegion, CharacterDefinition, CulturalProfile, GenerationError,
    GenerationProfile, GenerationSlot, PartId, PlayerAppearance, SkeletonFamily, WeightedPart,
    WeightedWardrobe, bundled_human_catalog, generate_character,
};
use crate::cutout::CutoutTemplate;
use crate::items::ItemId;

/// Base attribute points every fighter starts from — the sum of the eight
/// per-kind base values ([`AttributeKind::base_total`]: seven 1s plus magie
/// 0), pinned by a test below.
const BUDGET_BASE: u32 = 7;
/// Attribute points per level for a non-boss opponent.
const POINTS_PER_LEVEL: u32 = 5;
/// Attribute points per level for a boss.
const BOSS_POINTS_PER_LEVEL: u32 = 6;
/// Extra attribute-total percent per completed lap of the ladder.
const LAP_BONUS_PERCENT: u32 = 20;

/// The reproducible campaign seed used by ordinary runs. Review builds may
/// replace it before entering an encounter without changing production save
/// or combat-RNG behavior.
pub const DEFAULT_CAMPAIGN_SEED: u64 = 0;

/// Test fixture that changes the first generated human's unlocked hair while
/// preserving every locked choice in the current bundled catalog.
#[cfg(test)]
pub(crate) const ALTERNATE_UNLOCKED_HAIR_CAMPAIGN_SEED: u64 = 26;

/// Stable authored identity of the first generated-human tracer bullet.
/// This deliberately does not reuse the display name: copy changes and the
/// Romanian lap suffix must not silently reroll the fighter.
pub const HOT_DE_CODRU_ENCOUNTER_ID: &str = "ladder.hot_de_codru.v1";

/// Seed shared by every encounter in one campaign. The first generated-human
/// slice derives its own seed from this value plus its authored encounter ID.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq)]
pub struct CampaignSeed(pub u64);

impl Default for CampaignSeed {
    fn default() -> Self {
        Self(DEFAULT_CAMPAIGN_SEED)
    }
}

/// Exact generated identity attached to the representative human opponent.
/// The resolved stable IDs remain authoritative in `definition`; `seed`
/// records the deterministic provenance used to select the unlocked parts.
#[derive(Component, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeededOpponent {
    pub encounter_id: String,
    pub seed: u64,
    pub definition: CharacterDefinition,
}

/// Resolved identity prepared before the arena transition. Keeping this as
/// run-scoped state lets saves and previews retain the exact stable IDs
/// rather than asking the current catalog/profile to recreate them later.
#[derive(Resource, Debug, Clone, PartialEq, Eq)]
pub struct PreparedEncounter(pub SeededOpponent);

/// Ordering seam for consumers that must observe the prepared encounter
/// identity (notably save capture) in the same update.
#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct PrepareEncounterSet;

/// One rung of the opponent ladder: pure static data the arena turns into a
/// fighter entity (attributes, AI profile, equipment) and the announcer and
/// progression read for flavor and rewards.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Opponent {
    /// Display name, also used for the arena label.
    pub name: &'static str,
    /// Enemy level fed into the reward and XP formulas.
    pub level: u32,
    /// Base attribute spread; laps past the first scale it (see
    /// [`scaled_attributes`]).
    pub attrs: Attributes,
    /// The `AiProfile` aggression this opponent fights with.
    pub aggression: f32,
    /// Catalog items the opponent spawns equipped with.
    pub equipment: &'static [ItemId],
    /// Explicit training, not inferred from positive NPC magic.
    pub known_spells: crate::spells::KnownSpells,
    /// Which runtime cutout skeleton the arena should render for this entry.
    pub cutout_template: CutoutTemplate,
    /// Bosses get a distinct label color, an announcer intro, and double XP.
    pub is_boss: bool,
    /// The announcer's intro line; only shown for bosses.
    pub intro_line: &'static str,
    /// This opponent's one muted accent hue (#118): a `Sprite::color` tint
    /// the arena applies to the clothing/accent parts of its cutout rig
    /// (never skin, outline, or the player's own untinted template) so every
    /// ladder entry reads as visually distinct on top of the shared folk
    /// palette. See `docs/art-direction.md`.
    pub accent_hue: Color,
}

impl Opponent {
    const fn with_spells(mut self, known: crate::spells::KnownSpells) -> Self {
        self.known_spells = known;
        self
    }
}

/// Shorthand for a ladder entry; keeps the [`LADDER`] table readable. The
/// spread comes in as a named-field [`Attributes`] literal (#128: positional
/// numbers stopped being readable at eight attributes).
#[allow(clippy::too_many_arguments)]
const fn opponent(
    name: &'static str,
    level: u32,
    attrs: Attributes,
    aggression: f32,
    equipment: &'static [ItemId],
    cutout_template: CutoutTemplate,
    is_boss: bool,
    intro_line: &'static str,
    accent_hue: Color,
) -> Opponent {
    Opponent {
        name,
        level,
        attrs,
        aggression,
        equipment,
        known_spells: crate::spells::KnownSpells::EMPTY,
        cutout_template,
        is_boss,
        intro_line,
        accent_hue,
    }
}

/// One muted accent hue per ladder entry (#118), applied as a `Sprite::color`
/// tint on the clothing/accent parts of that opponent's cutout rig only
/// (never skin, outline, or the player's own untinted template). Kept light
/// enough to multiply over the shared folk-palette artwork as a wash rather
/// than a full recolor -- see `docs/art-direction.md`'s "one muted accent
/// hue... on top of this shared base". Consecutive ladder entries are never
/// assigned the same hue (in fact every entry below is pairwise distinct).
const HOT_DE_CODRU_HUE: Color = Color::srgb(0.55, 0.68, 0.50); // mossy forest green: a woodland bandit
const STRIGOI_HUE: Color = Color::srgb(0.70, 0.68, 0.66); // pale ash gray: risen from the grave
const VARCOLAC_HUE: Color = Color::srgb(0.55, 0.60, 0.68); // storm slate-blue: a night predator
const CAPCAUN_HUE: Color = Color::srgb(0.72, 0.58, 0.42); // muddy ochre/clay: a hungry ogre
const MUMA_PADURII_HUE: Color = Color::srgb(0.50, 0.56, 0.38); // deep moss/olive: the forest mother
const IELE_HUE: Color = Color::srgb(0.68, 0.60, 0.74); // pale lavender mist: the fae dancers
const SOLOMONAR_HUE: Color = Color::srgb(0.48, 0.56, 0.66); // storm-cloud blue: the weather wizard
const BALAUR_HUE: Color = Color::srgb(0.42, 0.64, 0.60); // verdigris teal: the three-headed dragon
const ZMEU_HUE: Color = Color::srgb(0.74, 0.50, 0.34); // ember copper: the dragon boss
const ZMEUL_ZMEILOR_HUE: Color = Color::srgb(0.58, 0.42, 0.60); // muted royal plum: the dragon king

/// The full ladder, in fight order. Budgets, monotonic levels, and the boss
/// positions are pinned by the integrity tests below.
pub static LADDER: [Opponent; 10] = [
    opponent(
        "Hoț de codru",
        1,
        Attributes {
            putere: 2,
            agilitate: 2,
            vitalitate: 2,
            noroc: 1,
            atac: 2,
            aparare: 1,
            carisma: 1,
            magie: 1,
        },
        0.25,
        &[],
        CutoutTemplate::Human,
        false,
        "Un hoț de codru pândește punga voinicului. Păzea!",
        HOT_DE_CODRU_HUE,
    ),
    opponent(
        "Strigoi",
        2,
        Attributes {
            putere: 2,
            agilitate: 4,
            vitalitate: 2,
            noroc: 2,
            atac: 3,
            aparare: 2,
            carisma: 1,
            magie: 1,
        },
        0.5,
        &[],
        CutoutTemplate::Enemy,
        false,
        "Strigoiul s-a sculat din mormânt cu chef de harță.",
        STRIGOI_HUE,
    ),
    opponent(
        "Vârcolac",
        3,
        Attributes {
            putere: 4,
            agilitate: 4,
            vitalitate: 3,
            noroc: 2,
            atac: 5,
            aparare: 2,
            carisma: 1,
            magie: 1,
        },
        0.8,
        &[],
        CutoutTemplate::Enemy,
        false,
        "Vârcolacul a mirosit sânge proaspăt în arenă.",
        VARCOLAC_HUE,
    ),
    opponent(
        "Căpcăun",
        4,
        Attributes {
            putere: 7,
            agilitate: 2,
            vitalitate: 5,
            noroc: 2,
            atac: 4,
            aparare: 5,
            carisma: 1,
            magie: 1,
        },
        0.6,
        &[],
        CutoutTemplate::Enemy,
        false,
        "Căpcăunul n-a mai mâncat de aseară. Ghinion pentru cine-i iese în cale.",
        CAPCAUN_HUE,
    ),
    opponent(
        "Muma Pădurii",
        5,
        Attributes {
            putere: 4,
            agilitate: 3,
            vitalitate: 9,
            noroc: 6,
            atac: 3,
            aparare: 5,
            carisma: 3,
            magie: 4,
        },
        0.45,
        &[],
        CutoutTemplate::Boss,
        true,
        "Se întunecă senin: Muma Pădurii iese din desiș, iar codrul tace!",
        MUMA_PADURII_HUE,
    ),
    opponent(
        "Iele",
        6,
        Attributes {
            putere: 4,
            agilitate: 8,
            vitalitate: 4,
            noroc: 4,
            atac: 5,
            aparare: 4,
            carisma: 4,
            magie: 4,
        },
        0.55,
        &[],
        CutoutTemplate::Enemy,
        false,
        "Ielele dansează în arenă — cine le calcă hora, pățește.",
        IELE_HUE,
    ),
    opponent(
        "Solomonar",
        7,
        Attributes {
            putere: 5,
            agilitate: 4,
            vitalitate: 6,
            noroc: 6,
            atac: 5,
            aparare: 4,
            carisma: 4,
            magie: 8,
        },
        0.5,
        &[],
        CutoutTemplate::Human,
        false,
        "Solomonarul a coborât de pe nori, cu grindina în traistă.",
        SOLOMONAR_HUE,
    )
    .with_spells(crate::spells::KnownSpells::FIRE),
    opponent(
        "Balaur cu trei capete",
        8,
        Attributes {
            putere: 9,
            agilitate: 4,
            vitalitate: 9,
            noroc: 4,
            atac: 8,
            aparare: 8,
            carisma: 2,
            magie: 3,
        },
        0.7,
        &[],
        CutoutTemplate::Boss,
        false,
        "Trei capete, un singur gând: balaurul vrea prânzul.",
        BALAUR_HUE,
    ),
    opponent(
        "Zmeu",
        9,
        Attributes {
            putere: 9,
            agilitate: 7,
            vitalitate: 8,
            noroc: 5,
            atac: 9,
            aparare: 8,
            carisma: 4,
            magie: 2,
        },
        0.85,
        &[ItemId::Palos],
        CutoutTemplate::Boss,
        false,
        "Zmeul a furat soarele și acum vrea și arena.",
        ZMEU_HUE,
    ),
    opponent(
        "Zmeul Zmeilor",
        10,
        Attributes {
            putere: 11,
            agilitate: 8,
            vitalitate: 11,
            noroc: 8,
            atac: 10,
            aparare: 9,
            carisma: 5,
            magie: 5,
        },
        0.75,
        &[ItemId::BuzduganCuTreiPeceti, ItemId::CamasaDeZale],
        CutoutTemplate::Boss,
        true,
        "Cutremur în arenă: Zmeul Zmeilor, spaima voinicilor, intră cu buzduganul în mână!",
        ZMEUL_ZMEILOR_HUE,
    ),
];

/// The attribute-point budget of an opponent: `7 + 5 * level` for regular
/// creatures, `7 + 6 * level` for bosses (#128 widened both, see the module
/// docs).
pub fn attribute_budget(level: u32, is_boss: bool) -> u32 {
    let per_level = if is_boss {
        BOSS_POINTS_PER_LEVEL
    } else {
        POINTS_PER_LEVEL
    };
    BUDGET_BASE + per_level * level
}

/// Total attribute points of a spread, over all eight kinds.
pub fn attribute_total(attrs: &Attributes) -> u32 {
    attrs.total()
}

/// Scales `base` for the given 1-based `lap`: the attribute total grows by
/// [`LAP_BONUS_PERCENT`] per completed lap, rounded half-up, and the growth
/// is distributed over the attributes by largest remainder (ties resolved in
/// [`AttributeKind::ALL`] order), so the scaled total always matches the
/// rounded target exactly. Lap 1 is the identity.
pub fn scaled_attributes(base: &Attributes, lap: u32) -> Attributes {
    // Float-free integer math: the multiplier is `numerator / 100`.
    let numerator = (100 + LAP_BONUS_PERCENT * lap.saturating_sub(1)) as u64;
    let scaled = AttributeKind::ALL.map(|kind| base.get(kind) as u64 * numerator);
    let target = (scaled.iter().sum::<u64>() + 50) / 100;
    let mut values = scaled.map(|value| value / 100);
    let mut extra = target - values.iter().sum::<u64>();
    let mut order = [0usize, 1, 2, 3, 4, 5, 6, 7];
    order.sort_by_key(|&i| std::cmp::Reverse(scaled[i] % 100));
    for &i in &order {
        if extra == 0 {
            break;
        }
        values[i] += 1;
        extra -= 1;
    }
    let mut result = Attributes::default();
    for (index, kind) in AttributeKind::ALL.into_iter().enumerate() {
        *result.get_mut(kind) = values[index] as u32;
    }
    result
}

/// Marker (plus intro line) for a boss fighter entity: the arena attaches it
/// so the label turns the boss color and the announcer opens with the boss's
/// own intro line.
#[derive(Component, Debug, Clone, Copy, PartialEq, Eq)]
pub struct Boss {
    /// The announcer line this boss enters the arena with.
    pub intro_line: &'static str,
}

/// The run's position on the ladder: the 0-based index of the *next*
/// opponent, advanced on victory (see the progression flow) and reset with
/// the run. Indices past the ladder's end wrap into further laps with
/// scaled attributes.
#[derive(Resource, Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LadderProgress(pub usize);

impl LadderProgress {
    /// The opponent of the current fight.
    pub fn opponent(&self) -> &'static Opponent {
        &LADDER[self.0 % LADDER.len()]
    }

    /// The 1-based lap of the current fight: 1 for the first pass over the
    /// ladder, 2 after beating opponent 10, and so on.
    pub fn lap(&self) -> u32 {
        (self.0 / LADDER.len()) as u32 + 1
    }

    /// The current opponent's attributes, scaled for the current lap.
    pub fn attributes(&self) -> Attributes {
        scaled_attributes(&self.opponent().attrs, self.lap())
    }

    /// The label text for the current opponent: the plain name on the first
    /// lap, "Nume (Turul N)" from the second lap on.
    pub fn display_name(&self) -> String {
        let opponent = self.opponent();
        match self.lap() {
            1 => opponent.name.to_string(),
            lap => format!("{} (Turul {lap})", opponent.name),
        }
    }

    /// Moves to the next opponent; called on victory.
    pub fn advance(&mut self) {
        self.0 += 1;
    }

    /// Whether the current fight is the last ladder entry on lap 1 — the
    /// lap-1 final boss whose defeat ends the run with the victory screen
    /// (#26). Later laps loop as usual.
    pub fn is_final_lap_one_fight(&self) -> bool {
        self.0 == LADDER.len() - 1
    }

    /// Generates the one representative human opponent migrated by #319.
    /// Every other ladder entry, including the Solomonar human template,
    /// returns `None` and stays on the existing authored-template path.
    pub fn seeded_opponent(
        &self,
        campaign_seed: CampaignSeed,
    ) -> Option<Result<SeededOpponent, GenerationError>> {
        self.seeded_opponent_provenance(campaign_seed)
            .map(|_| hot_de_codru(campaign_seed))
    }

    fn seeded_opponent_provenance(
        &self,
        campaign_seed: CampaignSeed,
    ) -> Option<(&'static str, u64)> {
        self.0.is_multiple_of(LADDER.len()).then(|| {
            (
                HOT_DE_CODRU_ENCOUNTER_ID,
                derive_encounter_seed(campaign_seed.0, HOT_DE_CODRU_ENCOUNTER_ID),
            )
        })
    }
}

fn hot_de_codru(campaign_seed: CampaignSeed) -> Result<SeededOpponent, GenerationError> {
    let seed = derive_encounter_seed(campaign_seed.0, HOT_DE_CODRU_ENCOUNTER_ID);
    let identity =
        &HOT_DE_CODRU_IDENTITIES[(campaign_seed.0 % HOT_DE_CODRU_IDENTITIES.len() as u64) as usize];
    let profile = hot_de_codru_profile(identity)?;
    let definition = generate_character(
        seed,
        &profile,
        bundled_human_catalog().map_err(GenerationError::from)?,
    )?;

    Ok(SeededOpponent {
        encounter_id: HOT_DE_CODRU_ENCOUNTER_ID.to_owned(),
        seed,
        definition,
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AuthoredHumanIdentity {
    body: &'static str,
    face: &'static str,
    hair: &'static str,
    torso: &'static str,
    legs: &'static str,
    feet: &'static str,
}

const HOT_DE_CODRU_IDENTITIES: [AuthoredHumanIdentity; 4] = [
    AuthoredHumanIdentity {
        body: "human.body.zvelt.v1",
        face: "human.face.haiduc.v1",
        hair: "human.hair.plete.v1",
        torso: "human.torso.ie_altita.v1",
        legs: "human.legs.itari.v1",
        feet: "human.feet.opinci.v1",
    },
    AuthoredHumanIdentity {
        body: "human.body.voinic.v1",
        face: "human.face.voinic.v1",
        hair: "human.hair.voinic_scurt.v1",
        torso: "human.torso.camasa_voiniceasca.v1",
        legs: "human.legs.cioareci_voinicesti.v1",
        feet: "human.feet.opinci.v1",
    },
    AuthoredHumanIdentity {
        body: "human.body.vanjos.v1",
        face: "human.face.cioban.v1",
        hair: "human.hair.prins.v1",
        torso: "human.torso.camasa_ciobaneasca.v1",
        legs: "human.legs.cioareci.v1",
        feet: "human.feet.opinci.v1",
    },
    AuthoredHumanIdentity {
        body: "human.body.ucenic_solomonar.v1",
        face: "human.face.ucenic_solomonar.v1",
        hair: "human.hair.ucenic_ciuf.v1",
        torso: "human.torso.suman_de_ucenic.v1",
        legs: "human.legs.cioareci_de_ucenic.v1",
        feet: "human.feet.opinci.v1",
    },
];

fn hot_de_codru_profile(
    identity: &AuthoredHumanIdentity,
) -> Result<GenerationProfile, GenerationError> {
    let appearance = PlayerAppearance::default();
    let slots = vec![
        weighted_slot(BodyRegion::Body, &[identity.body])?,
        weighted_slot(BodyRegion::Face, &[identity.face])?,
        weighted_slot(BodyRegion::Hair, &[identity.hair])?,
    ];
    let mut profile = GenerationProfile::new(
        SkeletonFamily::Human,
        CulturalProfile {
            tags: vec!["romanian".to_owned()],
        },
        appearance,
        slots,
    );
    profile.wardrobes = vec![WeightedWardrobe::new(
        authored_part(identity.torso)?,
        authored_part(identity.legs)?,
        authored_part(identity.feet)?,
        1,
    )];
    Ok(profile)
}

fn weighted_slot(
    region: BodyRegion,
    ids: &[&'static str],
) -> Result<GenerationSlot, GenerationError> {
    Ok(GenerationSlot::new(
        region,
        ids.iter()
            .map(|id| authored_part(id).map(|id| WeightedPart::new(id, 1)))
            .collect::<Result<Vec<_>, _>>()?,
    ))
}

fn authored_part(value: &'static str) -> Result<PartId, GenerationError> {
    PartId::new(value).map_err(GenerationError::from)
}

/// Stable FNV-1a derivation over the little-endian campaign seed followed by
/// the authored encounter ID. This intentionally avoids randomized standard
/// hashers so the same inputs remain portable across native and wasm builds.
fn derive_encounter_seed(campaign_seed: u64, encounter_id: &str) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;

    campaign_seed
        .to_le_bytes()
        .into_iter()
        .chain(encounter_id.bytes())
        .fold(FNV_OFFSET, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME)
        })
}

/// Registers the ladder-position resource; the ladder itself is static data.
pub struct RosterPlugin;

impl Plugin for RosterPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<LadderProgress>()
            .init_resource::<CampaignSeed>()
            .add_systems(Update, prepare_seeded_opponent.in_set(PrepareEncounterSet));
    }
}

fn prepare_seeded_opponent(
    mut commands: Commands,
    ladder: Res<LadderProgress>,
    campaign_seed: Res<CampaignSeed>,
    prepared: Option<Res<PreparedEncounter>>,
) {
    let Some((encounter_id, seed)) = ladder.seeded_opponent_provenance(*campaign_seed) else {
        if prepared.is_some() {
            commands.remove_resource::<PreparedEncounter>();
        }
        return;
    };
    if prepared
        .as_deref()
        .is_some_and(|existing| existing.0.encounter_id == encounter_id && existing.0.seed == seed)
    {
        // A loaded definition is authoritative. Do not resolve today's profile
        // or catalog merely to rediscover an identity the save already owns.
        return;
    }

    match ladder.seeded_opponent(*campaign_seed) {
        Some(Ok(generated)) => {
            commands.insert_resource(PreparedEncounter(generated));
        }
        Some(Err(error)) => {
            warn!("could not prepare seeded opponent identity: {error}");
            commands.remove_resource::<PreparedEncounter>();
        }
        None => {
            warn!("representative encounter provenance disappeared before generation");
            commands.remove_resource::<PreparedEncounter>();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::items::Slot;

    #[test]
    fn authored_roster_part_ids_propagate_validation_errors() {
        assert!(authored_part("").is_err());
    }

    #[test]
    fn hot_de_codru_profiles_lock_each_complete_authored_identity() {
        for identity in HOT_DE_CODRU_IDENTITIES {
            let profile = hot_de_codru_profile(&identity).unwrap();
            let only_candidate = |region| {
                let candidates = &profile
                    .slots
                    .iter()
                    .find(|slot| slot.region == region)
                    .expect("required slot exists")
                    .candidates;
                assert_eq!(candidates.len(), 1);
                candidates[0].id.as_str()
            };

            assert_eq!(only_candidate(BodyRegion::Body), identity.body);
            assert_eq!(only_candidate(BodyRegion::Face), identity.face);
            assert_eq!(only_candidate(BodyRegion::Hair), identity.hair);
            assert_eq!(profile.wardrobes.len(), 1);
            assert_eq!(profile.wardrobes[0].torso.as_str(), identity.torso);
            assert_eq!(profile.wardrobes[0].legs.as_str(), identity.legs);
            assert_eq!(profile.wardrobes[0].feet.as_str(), identity.feet);
        }
    }

    #[test]
    fn campaign_seeds_reach_all_four_complete_authored_identities() {
        let identities = (0..256)
            .map(|seed| {
                let generated = LadderProgress(0)
                    .seeded_opponent(CampaignSeed(seed))
                    .unwrap()
                    .unwrap();
                (
                    generated.definition.parts.body.as_str().to_owned(),
                    generated.definition.parts.face.as_str().to_owned(),
                    generated.definition.parts.hair.as_str().to_owned(),
                    generated.definition.parts.torso.as_str().to_owned(),
                    generated.definition.parts.legs.as_str().to_owned(),
                    generated.definition.parts.feet.as_str().to_owned(),
                )
            })
            .collect::<std::collections::BTreeSet<_>>();

        assert_eq!(
            identities,
            [
                (
                    "human.body.zvelt.v1",
                    "human.face.haiduc.v1",
                    "human.hair.plete.v1",
                    "human.torso.ie_altita.v1",
                    "human.legs.itari.v1",
                    "human.feet.opinci.v1",
                ),
                (
                    "human.body.voinic.v1",
                    "human.face.voinic.v1",
                    "human.hair.voinic_scurt.v1",
                    "human.torso.camasa_voiniceasca.v1",
                    "human.legs.cioareci_voinicesti.v1",
                    "human.feet.opinci.v1",
                ),
                (
                    "human.body.vanjos.v1",
                    "human.face.cioban.v1",
                    "human.hair.prins.v1",
                    "human.torso.camasa_ciobaneasca.v1",
                    "human.legs.cioareci.v1",
                    "human.feet.opinci.v1",
                ),
                (
                    "human.body.ucenic_solomonar.v1",
                    "human.face.ucenic_solomonar.v1",
                    "human.hair.ucenic_ciuf.v1",
                    "human.torso.suman_de_ucenic.v1",
                    "human.legs.cioareci_de_ucenic.v1",
                    "human.feet.opinci.v1",
                ),
            ]
            .into_iter()
            .map(|(body, face, hair, torso, legs, feet)| {
                (
                    body.to_owned(),
                    face.to_owned(),
                    hair.to_owned(),
                    torso.to_owned(),
                    legs.to_owned(),
                    feet.to_owned(),
                )
            })
            .collect()
        );
    }

    #[test]
    fn representative_profile_does_not_claim_an_unrendered_waist_part() {
        for campaign_seed in 0..64 {
            let generated = LadderProgress(0)
                .seeded_opponent(CampaignSeed(campaign_seed))
                .expect("the representative encounter is generated")
                .expect("the bundled profile resolves");
            assert_eq!(generated.definition.parts.waist, None);
        }
    }

    #[test]
    fn roster_prepares_the_representative_identity_before_combat() {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, RosterPlugin));

        app.update();

        let prepared = app
            .world()
            .get_resource::<PreparedEncounter>()
            .expect("the first encounter identity is prepared before entering the arena");
        let expected = LadderProgress(0)
            .seeded_opponent(CampaignSeed::default())
            .expect("the first encounter is generated")
            .expect("the bundled profile resolves");
        assert_eq!(&prepared.0, &expected);
    }

    #[test]
    fn a_restored_resolved_identity_is_not_regenerated_from_the_current_catalog() {
        let mut persisted = LadderProgress(0)
            .seeded_opponent(CampaignSeed::default())
            .expect("the first encounter is generated")
            .expect("the bundled profile resolves");
        persisted.definition.parts.hair =
            PartId::new("human.hair.retired-but-persisted.v1").expect("test ID is valid");
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, RosterPlugin));
        app.insert_resource(PreparedEncounter(persisted.clone()));

        app.update();

        assert_eq!(app.world().resource::<PreparedEncounter>().0, persisted);
    }

    #[test]
    fn the_ladder_names_the_ten_creatures_in_spec_order() {
        let names: Vec<&str> = LADDER.iter().map(|opponent| opponent.name).collect();
        assert_eq!(
            names,
            vec![
                "Hoț de codru",
                "Strigoi",
                "Vârcolac",
                "Căpcăun",
                "Muma Pădurii",
                "Iele",
                "Solomonar",
                "Balaur cu trei capete",
                "Zmeu",
                "Zmeul Zmeilor",
            ]
        );
    }

    #[test]
    fn levels_increase_strictly_from_one_to_ten() {
        for (index, opponent) in LADDER.iter().enumerate() {
            assert_eq!(
                opponent.level,
                index as u32 + 1,
                "{} sits at index {index}",
                opponent.name
            );
        }
    }

    #[test]
    fn exactly_the_fifth_and_tenth_opponents_are_bosses() {
        for (index, opponent) in LADDER.iter().enumerate() {
            assert_eq!(
                opponent.is_boss,
                index == 4 || index == 9,
                "{} (index {index})",
                opponent.name
            );
        }
    }

    #[test]
    fn every_spread_matches_its_budget() {
        for opponent in &LADDER {
            assert_eq!(
                attribute_total(&opponent.attrs),
                attribute_budget(opponent.level, opponent.is_boss),
                "{} (level {}, boss: {})",
                opponent.name,
                opponent.level,
                opponent.is_boss
            );
        }
    }

    #[test]
    fn the_budget_formulas_match_the_spec() {
        assert_eq!(attribute_budget(1, false), 12, "7 + 5 * 1");
        assert_eq!(attribute_budget(9, false), 52);
        assert_eq!(attribute_budget(5, true), 37, "7 + 6 * 5");
        assert_eq!(attribute_budget(10, true), 67);
    }

    /// [`BUDGET_BASE`] is defined as "every fighter's unallocated total";
    /// this pins it to the character model's own base values so the two
    /// can't drift apart silently.
    #[test]
    fn the_budget_base_matches_the_character_models_base_total() {
        assert_eq!(BUDGET_BASE, AttributeKind::base_total());
    }

    #[test]
    fn every_aggression_is_a_valid_profile_knob() {
        for opponent in &LADDER {
            assert!(
                (0.0..=1.0).contains(&opponent.aggression),
                "{} aggression {}",
                opponent.name,
                opponent.aggression
            );
        }
    }

    #[test]
    fn equipment_ids_resolve_in_the_catalog_without_slot_clashes() {
        for opponent in &LADDER {
            let mut slots: Vec<Slot> = Vec::new();
            for &id in opponent.equipment {
                let item = id.item();
                assert_eq!(item.id, id, "{}: {id:?} resolves", opponent.name);
                assert!(
                    !slots.contains(&item.slot),
                    "{}: two items in {:?}",
                    opponent.name,
                    item.slot
                );
                slots.push(item.slot);
            }
        }
    }

    #[test]
    fn the_zmeu_carries_the_palos_and_the_boss_zmeu_its_full_kit() {
        assert_eq!(LADDER[8].equipment, &[ItemId::Palos]);
        assert_eq!(
            LADDER[9].equipment,
            &[ItemId::BuzduganCuTreiPeceti, ItemId::CamasaDeZale]
        );
        for opponent in &LADDER[..8] {
            assert!(
                opponent.equipment.is_empty(),
                "{} fights bare",
                opponent.name
            );
        }
    }

    #[test]
    fn every_intro_line_is_plain_filled_text() {
        for opponent in &LADDER {
            assert!(!opponent.intro_line.is_empty(), "{}", opponent.name);
            assert!(
                !opponent.intro_line.contains('{'),
                "{} intro carries an unfilled placeholder",
                opponent.name
            );
        }
    }

    #[test]
    fn progress_starts_at_the_first_opponent_and_advances_in_order() {
        let mut progress = LadderProgress::default();
        assert_eq!(progress.opponent().name, "Hoț de codru");
        assert_eq!(progress.lap(), 1);
        for expected in &LADDER {
            assert_eq!(progress.opponent(), expected);
            progress.advance();
        }
        assert_eq!(progress, LadderProgress(10));
    }

    #[test]
    fn past_the_tenth_win_the_ladder_loops_into_the_next_lap() {
        let progress = LadderProgress(10);
        assert_eq!(progress.opponent().name, "Hoț de codru");
        assert_eq!(progress.lap(), 2);
        assert_eq!(LadderProgress(19).lap(), 2);
        assert_eq!(LadderProgress(20).lap(), 3);
        assert_eq!(LadderProgress(24).opponent().name, "Muma Pădurii");
    }

    #[test]
    fn only_the_tenth_fight_of_lap_one_is_the_final_lap_one_fight() {
        assert!(LadderProgress(9).is_final_lap_one_fight());
        assert!(!LadderProgress(0).is_final_lap_one_fight());
        assert!(!LadderProgress(8).is_final_lap_one_fight());
        assert!(
            !LadderProgress(19).is_final_lap_one_fight(),
            "the lap-2 Zmeul Zmeilor keeps the loop behavior"
        );
    }

    #[test]
    fn lap_labels_appear_from_the_second_lap_on() {
        assert_eq!(LadderProgress(0).display_name(), "Hoț de codru");
        assert_eq!(LadderProgress(9).display_name(), "Zmeul Zmeilor");
        assert_eq!(LadderProgress(10).display_name(), "Hoț de codru (Turul 2)");
        assert_eq!(LadderProgress(24).display_name(), "Muma Pădurii (Turul 3)");
    }

    #[test]
    fn the_first_lap_leaves_attributes_untouched() {
        for opponent in &LADDER {
            assert_eq!(scaled_attributes(&opponent.attrs, 1), opponent.attrs);
        }
    }

    #[test]
    fn every_second_lap_total_is_the_rounded_twenty_percent_bump() {
        for (lap, percent) in [(2, 120), (3, 140), (4, 160)] {
            for opponent in &LADDER {
                let base = attribute_total(&opponent.attrs);
                let scaled = attribute_total(&scaled_attributes(&opponent.attrs, lap));
                let expected = (base * percent + 50) / 100;
                assert_eq!(
                    scaled, expected,
                    "{} lap {lap}: total {base} must scale to {expected}",
                    opponent.name
                );
                assert!(
                    scaled > base,
                    "{} lap {lap} must be stronger",
                    opponent.name
                );
            }
        }
    }

    #[test]
    fn lap_scaling_distributes_by_largest_remainder() {
        // Hoț de codru 2/2/2/1/2/1/1/1 (total 12) on lap 2: target
        // round(14.4) = 14; every attribute floors (sum 12), and the two
        // extra points land on putere and agilitate (the first of the tied
        // largest remainders, in AttributeKind::ALL order).
        assert_eq!(
            scaled_attributes(&LADDER[0].attrs, 2),
            Attributes {
                putere: 3,
                agilitate: 3,
                vitalitate: 2,
                noroc: 1,
                atac: 2,
                aparare: 1,
                carisma: 1,
                magie: 1,
            }
        );
    }

    #[test]
    fn every_opponent_declares_exactly_one_accent_hue_with_no_adjacent_duplicates() {
        // #118: the roster has no visual identity without a per-opponent
        // accent hue. Every entry must carry one, and consecutive ladder
        // opponents (the ones a player sees back-to-back) must not share it.
        for opponent in &LADDER {
            assert_ne!(
                opponent.accent_hue,
                Color::WHITE,
                "{} must declare a real accent hue, not an untinted placeholder",
                opponent.name
            );
        }
        for pair in LADDER.windows(2) {
            assert_ne!(
                pair[0].accent_hue, pair[1].accent_hue,
                "{} and {} are adjacent on the ladder and must not share an accent hue",
                pair[0].name, pair[1].name
            );
        }
    }

    #[test]
    fn no_attribute_ever_shrinks_across_laps() {
        for lap in 1..=5 {
            for opponent in &LADDER {
                let scaled = scaled_attributes(&opponent.attrs, lap);
                for kind in AttributeKind::ALL {
                    assert!(
                        scaled.get(kind) >= opponent.attrs.get(kind),
                        "{} lap {lap}: {kind:?}",
                        opponent.name
                    );
                }
            }
        }
    }
}
