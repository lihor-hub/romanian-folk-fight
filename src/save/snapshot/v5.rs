//! Frozen former-current payload. V4 must reach this shape before v6 caster
//! defaults are added; older migrations never skip a version.

use super::*;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub(super) struct SnapshotV5 {
    pub version: u32,
    pub name: String,
    pub attrs: SavedAttributes,
    #[serde(default)]
    pub appearance: PlayerAppearance,
    pub definition: Box<CharacterDefinition>,
    pub level: u32,
    pub xp: u32,
    pub unspent_points: u32,
    pub wallet: u32,
    #[serde(default)]
    pub lifetime_earnings: u32,
    pub owned_items: Vec<String>,
    pub equipped: Vec<String>,
    pub ladder_progress: usize,
    pub lap: u32,
    pub campaign_seed: u64,
    pub seeded_opponent: Option<Box<SeededOpponent>>,
    #[serde(default)]
    pub resume_destination: ResumeDestination,
}

impl Migrate for SnapshotV5 {
    type Next = SaveGame;

    fn migrate(self) -> SaveGame {
        let caster = crate::spells::CasterState::migrated(&self.attrs.into());
        SaveGame {
            version: 6,
            name: self.name,
            attrs: self.attrs,
            appearance: self.appearance,
            definition: self.definition,
            level: self.level,
            xp: self.xp,
            unspent_points: self.unspent_points,
            wallet: self.wallet,
            lifetime_earnings: self.lifetime_earnings,
            owned_items: self.owned_items,
            equipped: self.equipped,
            ladder_progress: self.ladder_progress,
            lap: self.lap,
            campaign_seed: self.campaign_seed,
            seeded_opponent: self.seeded_opponent,
            resume_destination: self.resume_destination,
            known_spells: caster.known.ids().collect(),
            current_mana: caster.current_mana,
        }
    }
}
