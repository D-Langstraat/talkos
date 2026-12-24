//! Paco's character: what he answers for himself, always the same.
//!
//! The questions and answers are in the language files, `lang/en/paco.toml`.

use super::character_canon::CharacterCanon;
use crate::core::lang;

/// Paco's canon in the language that is spoken now.
pub fn initialize_paco_canon() -> CharacterCanon {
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
