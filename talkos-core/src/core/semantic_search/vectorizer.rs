// ============================================================================
// File: talkos-core/src/core/semantic_search/vectorizer.rs
// Module: Feature-Hashed Fixed Vectorizer
// ----------------------------------------------------------------------------
// PURPOSE
// --------
// Turns text into a vector of a fixed width, so that search can compare texts
// by numbers (ST-0205). No model is needed: this works on every computer and
// always gives the same result.
//
// Each word is hashed, and the hash decides which of the 4096 places it counts
// in. Two texts are close when they share words. Text with the same meaning in
// other words is not found this way; meaning.rs does that.
//
// This vectorizer:
//   1. Uses feature hashing with blake3 for deterministic hashing
//   2. Applies sqrt(tf) weighting per token
//   3. Produces 4096-dim f32 vectors
//   4. L2-normalizes the final vector
//
// The search service compares a question with every stored vector. database.rs
// saves them in the form of packed.rs.
// ============================================================================

use super::tokenizer::tokenize;
use blake3;
use std::collections::HashMap;

// ============================================================================
// Constants
// ============================================================================

/// Fixed dimension for all vectors (locked decision: ST-0205)
///
/// Vectors of another width can not be compared with the stored ones.
pub const VECTOR_DIMS: usize = 4096;

/// Vector version (locked decision: ST-0205). It is saved with each vector, so
/// that vectors made in another way are not mixed up with these.
pub const VECTOR_VERSION: u32 = 1;

// ============================================================================
// Hashing
// ============================================================================

/// Compute a stable 64-bit hash for a token using blake3.
///
/// Uses blake3(token_bytes) and takes the first 8 bytes as a u64
/// (little-endian), ensuring deterministic hashing across platforms.
fn hash64(token: &str) -> u64 {
    let hash = blake3::hash(token.as_bytes());
    let bytes = hash.as_bytes();
    // Take first 8 bytes as u64 (little-endian)
    u64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ])
}

// ============================================================================
// Vectorization
// ============================================================================

/// Convert a list of tokens into a fixed-dimension L2-normalized vector.
///
/// Algorithm:
///   1. Count token frequencies (tf)
///   2. For each unique token:
///      - Compute hash64(token)
///      - bucket_idx = hash % dims
///      - sign = +1 if (hash >> 63) & 1 == 0, else -1
///      - weight = sqrt(tf)
///      - vec[bucket_idx] += sign * weight
///   3. L2-normalize the vector
///
/// # Arguments
/// * `tokens` - List of tokens to vectorize
///
/// # Returns
/// Vector of f32 values with length == VECTOR_DIMS (4096), L2-normalized
pub fn vectorize_tokens(tokens: &[String]) -> Vec<f32> {
    let dims = VECTOR_DIMS;
    let mut vec = vec![0.0f32; dims];

    // Count token frequencies
    let mut tf: HashMap<String, u32> = HashMap::new();
    for token in tokens {
        *tf.entry(token.clone()).or_insert(0) += 1;
    }

    // Apply feature hashing with sqrt(tf) weighting
    for (token, count) in tf.iter() {
        let hash = hash64(token);
        let idx = (hash % dims as u64) as usize;
        // Two words can fall into the same place. Because half of all words
        // count as negative, such accidents cancel out on average, instead of
        // making every text a little more alike. The place comes from the low
        // bits of the hash and the sign from the top one, so they do not
        // depend on each other.
        let sign = if ((hash >> 63) & 1) == 0 { 1.0 } else { -1.0 };
        let weight = (*count as f32).sqrt();
        vec[idx] += sign * weight;
    }

    // L2-normalize
    let norm: f32 = vec.iter().map(|x| x * x).sum::<f32>().sqrt();
    if norm > 0.0 {
        for x in vec.iter_mut() {
            *x /= norm;
        }
    }
    // If norm == 0, leave as all zeros (caller can decide to skip storing/searching)

    vec
}

/// Tokenize text and convert it into a fixed-dimension L2-normalized vector.
///
/// This is a convenience function that combines tokenization (ST-0204) with
/// vectorization.
///
/// # Arguments
/// * `text` - Input text to tokenize and vectorize
///
/// # Returns
/// Vector of f32 values with length == VECTOR_DIMS (4096), L2-normalized
pub fn vectorize_text(text: &str) -> Vec<f32> {
    let tokens = tokenize(text);
    vectorize_tokens(&tokens)
}

/// Compute cosine similarity between two vectors.
///
/// Assumes both vectors are L2-normalized (which our vectorizer produces),
/// but works correctly even if they're not.
///
/// # Arguments
/// * `a` - First vector
/// * `b` - Second vector
///
/// # Returns
/// Cosine similarity in range [-1.0, 1.0], or 0.0 if one vector is all zeros
///
/// # Panics
/// Panics if vectors have different lengths
pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len(), "Vectors must have the same length");

    let dot_product: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();
    let norm_a: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let norm_b: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();

    if norm_a == 0.0 || norm_b == 0.0 {
        return 0.0;
    }

    dot_product / (norm_a * norm_b)
}

// ============================================================================
// Serialization Helpers
// ============================================================================

/// Serialize a vector to raw f32 bytes (little-endian), four for each number.
///
/// This is the whole form of a stored vector; packed.rs can read it.
///
/// # Arguments
/// * `v` - Vector to serialize
///
/// # Returns
/// Byte vector containing the serialized f32 values
pub fn serialize_f32_le(v: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(v.len() * 4);
    for &value in v {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}

/// Deserialize a vector from raw f32 bytes (little-endian).
///
/// # Arguments
/// * `bytes` - Byte slice containing serialized f32 values
///
/// # Returns
/// Vector of f32 values, or error if bytes length is not a multiple of 4
pub fn deserialize_f32_le(bytes: &[u8]) -> Result<Vec<f32>, String> {
    if !bytes.len().is_multiple_of(4) {
        return Err(format!(
            "Byte length {} is not a multiple of 4 (f32 size)",
            bytes.len()
        ));
    }

    let mut vec = Vec::with_capacity(bytes.len() / 4);
    for chunk in bytes.as_chunks::<4>().0 {
        let value = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        vec.push(value);
    }
    Ok(vec)
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    /// Two words give a vector of the full width.
    #[test]
    fn test_vectorize_tokens_produces_correct_length() {
        let tokens = vec!["hello".to_string(), "world".to_string()];
        let vec = vectorize_tokens(&tokens);
        assert_eq!(vec.len(), VECTOR_DIMS);
    }

    /// A text gives a vector of the full width.
    #[test]
    fn test_vectorize_text_produces_correct_length() {
        let vec = vectorize_text("hello world");
        assert_eq!(vec.len(), VECTOR_DIMS);
    }

    /// No tokens give a vector of zeros, not NaN.
    #[test]
    fn test_vectorize_empty_tokens() {
        let vec = vectorize_tokens(&[]);
        assert_eq!(vec.len(), VECTOR_DIMS);
        // Should be all zeros
        assert!(vec.iter().all(|&x| x == 0.0));
    }

    /// An empty text gives a vector of zeros.
    #[test]
    fn test_vectorize_empty_text() {
        let vec = vectorize_text("");
        assert_eq!(vec.len(), VECTOR_DIMS);
        // Should be all zeros (no tokens after tokenization)
        assert!(vec.iter().all(|&x| x == 0.0));
    }

    /// The vector has a length of one.
    #[test]
    fn test_vectorize_normalized() {
        let tokens = vec!["hello".to_string(), "world".to_string(), "test".to_string()];
        let vec = vectorize_tokens(&tokens);

        // Check that vector is normalized (L2 norm should be ~1.0)
        let norm: f32 = vec.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!(
            (norm - 1.0).abs() < 1e-5,
            "Vector should be L2-normalized, norm = {}",
            norm
        );
    }

    /// The same text gives exactly the same vector twice.
    #[test]
    fn test_vectorize_deterministic() {
        let text = "tts router selects backend based on config";
        let vec1 = vectorize_text(text);
        let vec2 = vectorize_text(text);

        // Vectors should be identical (bitwise equal)
        assert_eq!(vec1.len(), vec2.len());
        for (a, b) in vec1.iter().zip(vec2.iter()) {
            assert_eq!(*a, *b, "Vectors should be deterministic");
        }
    }

    /// A text with the same words is closer than one with other words.
    #[test]
    fn test_cosine_similarity_ranking() {
        // Test texts from ST-0205 requirements
        let text_a = "tts router selects backend based on config";
        let text_b = "router selects backend based on configuration"; // similar
        let text_c = "banana bicycle quantum wallpaper"; // unrelated

        let v_a = vectorize_text(text_a);
        let v_b = vectorize_text(text_b);
        let v_c = vectorize_text(text_c);

        let s_ab = cosine(&v_a, &v_b);
        let s_ac = cosine(&v_a, &v_c);

        // Similar texts should have higher cosine similarity than unrelated texts
        assert!(
            s_ab > s_ac,
            "Similar texts (s_ab={}) should have higher cosine similarity than unrelated (s_ac={})",
            s_ab,
            s_ac
        );

        // Optionally check that the difference is noticeable
        // (but don't hardcode a strict threshold as tokenization may change)
        let diff = s_ab - s_ac;
        assert!(
            diff > 0.0,
            "Similarity difference should be positive: s_ab - s_ac = {}",
            diff
        );
    }

    /// A vector compared with itself gives one.
    #[test]
    fn test_cosine_same_vector() {
        let vec = vectorize_text("hello world");
        let similarity = cosine(&vec, &vec);
        // Cosine of a vector with itself should be 1.0 (for normalized vectors)
        assert!(
            (similarity - 1.0).abs() < 1e-5,
            "Cosine of vector with itself should be 1.0"
        );
    }

    /// Texts without a common word stay in the valid range.
    #[test]
    fn test_cosine_orthogonal_vectors() {
        // Create two vectors with different tokens (likely orthogonal)
        let vec1 = vectorize_text("hello world");
        let vec2 = vectorize_text("banana quantum");
        let similarity = cosine(&vec1, &vec2);

        // Should be between -1 and 1
        assert!((-1.0..=1.0).contains(&similarity));
    }

    /// Zeros compared with zeros give 0, not NaN.
    #[test]
    fn test_cosine_zero_vectors() {
        let zero_vec = vec![0.0f32; VECTOR_DIMS];
        let similarity = cosine(&zero_vec, &zero_vec);
        assert_eq!(similarity, 0.0);
    }

    /// A vector is the same after writing and reading it.
    #[test]
    fn test_serialize_deserialize_roundtrip() {
        let original = vectorize_text("hello world test vectorization");
        let bytes = serialize_f32_le(&original);
        let deserialized = deserialize_f32_le(&bytes).expect("Deserialization should succeed");

        assert_eq!(original.len(), deserialized.len());
        for (a, b) in original.iter().zip(deserialized.iter()) {
            assert!((a - b).abs() < 1e-5, "Roundtrip should preserve values");
        }
    }

    /// Bytes that do not divide into numbers of four bytes give an error.
    #[test]
    fn test_deserialize_invalid_length() {
        let invalid_bytes = vec![0u8; 7]; // Not a multiple of 4
        let result = deserialize_f32_le(&invalid_bytes);
        assert!(result.is_err());
    }

    /// The same token gives the same hash twice.
    #[test]
    fn test_hash64_deterministic() {
        let token = "test_token";
        let hash1 = hash64(token);
        let hash2 = hash64(token);
        assert_eq!(hash1, hash2, "Hash should be deterministic");
    }

    /// Two different tokens give different hashes.
    #[test]
    fn test_hash64_different_tokens() {
        let hash1 = hash64("token1");
        let hash2 = hash64("token2");
        // Different tokens should (almost certainly) produce different hashes
        assert_ne!(hash1, hash2);
    }

    /// A repeated word changes only the length of the vector, and after scaling
    /// it points the same way.
    #[test]
    fn test_tf_weighting() {
        // Test that repeated tokens contribute more weight
        let tokens_single = vec!["hello".to_string()];
        let tokens_repeated = vec![
            "hello".to_string(),
            "hello".to_string(),
            "hello".to_string(),
        ];

        let vec_single = vectorize_tokens(&tokens_single);
        let vec_repeated = vectorize_tokens(&tokens_repeated);

        // Both should be normalized, but the repeated one should have different values
        // (though both normalized to unit length)
        let norm_single: f32 = vec_single.iter().map(|x| x * x).sum::<f32>().sqrt();
        let norm_repeated: f32 = vec_repeated.iter().map(|x| x * x).sum::<f32>().sqrt();

        // Both should be normalized to 1.0
        assert!((norm_single - 1.0).abs() < 1e-5);
        assert!((norm_repeated - 1.0).abs() < 1e-5);

        // The vectors should be different (repeated tokens have sqrt(3) weight vs sqrt(1))
        // but after normalization, they should point in the same direction
        let similarity = cosine(&vec_single, &vec_repeated);
        // They should be very similar (same direction, different magnitudes before normalization)
        assert!(
            similarity > 0.9,
            "Repeated tokens should produce similar direction"
        );
    }
}

// END OF FILE
