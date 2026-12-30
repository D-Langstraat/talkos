// ============================================================================
// File: talkos-core/src/core/assistant/which_setting.rs
// Module: Which Setting (notes only, no code)
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// This file holds no code any more. It keeps the thought behind a step that
// was taken out, when the model began to call Paco's skills as tools.
//
//   - The problem: Ubuntu has more settings than fit in the short list that a
//     sentence was read with. So "don't dim the screen" came back as "make
//     the screen brighter", the nearest thing on that list.
//   - What the step did: it held the names of all settings against the words
//     of the sentence. When one said more of it than what was read, the few
//     that fit best were shown to the model once more, each with what it can
//     be. The model only said which of them it was, or none. Those that lay
//     close in meaning were among them, for whoever knows no name.
//   - Now: the model picks the setting when it calls a tool. The list that it
//     sees is made in by_name.rs.
// ============================================================================

// END OF FILE
