use super::*;
use crate::spells::{CastRejection, SpellId};

#[test]
fn fire_consumer_announcer_is_silent_on_reject_and_appended_lines_do_not_draw_rng_or_change_old_slots()
 {
    for reason in [
        CastRejection::NotLiveDuel,
        CastRejection::WrongTurn,
        CastRejection::Busy,
        CastRejection::UnknownSpell,
        CastRejection::InsufficientMagic,
        CastRejection::InvalidCasterState,
        CastRejection::InsufficientMana,
        CastRejection::Restricted,
    ] {
        assert_eq!(
            event_key(CombatEvent::OutOfMana {
                spell: SpellId::DescantecDeFoc,
                reason
            }),
            None
        );
    }
    let cast = CombatEvent::Cast {
        spell: SpellId::DescantecDeFoc,
        source: CombatSide::Player,
        target: CombatSide::Enemy,
        mana_paid: 5,
        dmg: 16,
        guarded: false,
    };
    assert_eq!(event_key(cast), Some((LineKey::Cast, 16)));
    assert_eq!(
        event_key(CombatEvent::ManaRecovered { amount: 7 }),
        Some((LineKey::ManaRecovered, 7))
    );
    let mut state = AnnouncerState::default();
    let mut rng = ChaCha8Rng::seed_from_u64(20);
    for key in LineKey::ALL
        .into_iter()
        .filter(|key| key.index() < LineKey::Cast.index())
    {
        state.compose(key, "Voinicul", "Solomonar", 9, &mut rng);
    }
    let old = state.last;
    let before = rng.clone();
    for _ in 0..12 {
        for (key, value) in [(LineKey::Cast, 16), (LineKey::ManaRecovered, 7)] {
            let line = state.compose(key, "Voinicul", "Solomonar", value, &mut rng);
            assert!(!line.is_empty());
            assert!(!line.contains('{'));
        }
    }
    assert_eq!(
        &state.last[..LineKey::Cast.index()],
        &old[..LineKey::Cast.index()]
    );
    assert_eq!(rng.get_word_pos(), before.get_word_pos());
    assert_eq!(
        rng.random_range(0..100u32),
        before.clone().random_range(0..100u32)
    );
}
