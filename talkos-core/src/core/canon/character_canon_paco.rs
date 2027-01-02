// ============================================================================
// File: talkos-core/src/core/canon/character_canon_paco.rs
// Module: Paco's Character Canon
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Builds the canon of Paco: what he answers for himself, always the same.
//
//   - The questions and answers are in the language files, like
//     lang/en/paco.toml, so they can be changed without touching code.
//   - It is made once for each language, because that takes a while.
// ============================================================================

use super::character_canon::CharacterCanon;
use crate::core::lang;
use std::collections::BTreeMap;

/// Returns Paco's canon in the language that is spoken now.
pub fn initialize_paco_canon() -> CharacterCanon {
    static MADE: lang::Made<CharacterCanon> = lang::Made::new(BTreeMap::new());
    lang::made_once(&MADE, of_the_facts)
}

/// Makes the canon from the facts. The first question of a fact is the one it
/// is kept under, and the others become ways to ask it. A fact without a
/// question is left out.
fn of_the_facts() -> CharacterCanon {
    let mut canon = CharacterCanon::new();
    for fact in lang::about_paco() {
        let Some((question, others)) = fact.asks.split_first() else {
            continue;
        };
        canon.add_fact(question, &fact.says);
        for other in others {
            canon.add_alias(other, question);
        }
    }
    canon
}

// END OF FILE
