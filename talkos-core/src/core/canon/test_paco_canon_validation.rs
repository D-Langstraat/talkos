// ============================================================================
// Test: Paco Canon Validation
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Validates that all questions in Paco's character canon:
//   1. Do NOT conflict with OS canon (OS canon takes priority)
//   2. Resolve correctly through the CanonResolver
//   3. Are not falling to LLM when they should be in canon
// ============================================================================

#[cfg(test)]
mod tests {
    use super::super::os_canon::OsCanon;
    use super::super::resolver::CanonResolver;
    use crate::core::characters::Character;
    use crate::core::characters::paco::PacoCharacter;

    #[test]
    fn test_all_paco_canon_questions_not_in_os_canon() {
        let os_canon = OsCanon::new();
        let paco = PacoCharacter::new();
        let paco_canon = paco.character_canon();
        let resolver = CanonResolver::new();
        
        // Get all canonical questions from Paco's canon
        let paco_questions = paco_canon.list_questions();
        
        let mut conflicts = Vec::new();
        
        // Test each canonical question
        for question in &paco_questions {
            // Check if OS canon resolves it
            if os_canon.contains(question) {
                conflicts.push((question.clone(), "OS canon contains this question"));
            }
            
            // Check if it resolves through the resolver to OS canon
            let layer = resolver.identify_layer(question, paco_canon);
            match layer {
                Some("os") => {
                    conflicts.push((question.clone(), "Resolver identifies as OS canon"));
                }
                Some("character") => {
                    // Good - it's in character canon
                }
                Some(_) => {
                    // Unexpected layer type
                    conflicts.push((question.clone(), "Unexpected layer type"));
                }
                None => {
                    // This shouldn't happen if the question is in the list
                    conflicts.push((question.clone(), "Question in list but not resolving"));
                }
            }
        }
        
        // Report conflicts
        if !conflicts.is_empty() {
            let mut report = format!(
                "Found {} questions in Paco's canon that conflict with OS canon:\n\n",
                conflicts.len()
            );
            for (question, reason) in conflicts {
                report.push_str(&format!("  - '{}' ({})\n", question, reason));
            }
            panic!("{}", report);
        }
    }

    #[test]
    fn test_all_paco_canon_questions_resolve() {
        let resolver = CanonResolver::new();
        let paco = PacoCharacter::new();
        let paco_canon = paco.character_canon();
        
        // Get all canonical questions from Paco's canon
        let paco_questions = paco_canon.list_questions();
        
        let mut unresolved = Vec::new();
        
        for question in &paco_questions {
            match resolver.resolve(question, paco_canon) {
                Some(_) => {
                    // Good - it resolves
                }
                None => {
                    unresolved.push(question.clone());
                }
            }
        }
        
        if !unresolved.is_empty() {
            let mut report = format!(
                "Found {} questions in Paco's canon that don't resolve:\n\n",
                unresolved.len()
            );
            for question in unresolved {
                report.push_str(&format!("  - '{}'\n", question));
            }
            panic!("{}", report);
        }
    }

    #[test]
    fn test_paco_canon_source_tracking() {
        let resolver = CanonResolver::new();
        let paco = PacoCharacter::new();
        let paco_canon = paco.character_canon();
        
        // Get all canonical questions from Paco's canon
        let paco_questions = paco_canon.list_questions();
        
        let mut os_canon_resolutions = Vec::new();
        
        // Test that Paco's questions resolve to CharacterCanon, not OsCanon
        for question in &paco_questions {
            if let Some((_, source)) = resolver.resolve_with_source(question, paco_canon) {
                use crate::core::inference_router::CanonSource;
                match source {
                    CanonSource::OsCanon => {
                        os_canon_resolutions.push(question.clone());
                    }
                    CanonSource::CharacterCanon => {
                        // Good - this is expected
                    }
                    _ => {
                        // Other sources shouldn't happen for canon questions
                        os_canon_resolutions.push(question.clone());
                    }
                }
            }
        }
        
        if !os_canon_resolutions.is_empty() {
            let mut report = format!(
                "Found {} questions that resolve to OsCanon instead of CharacterCanon:\n\n",
                os_canon_resolutions.len()
            );
            for question in os_canon_resolutions {
                report.push_str(&format!("  - '{}'\n", question));
            }
            panic!("{}", report);
        }
    }
}

