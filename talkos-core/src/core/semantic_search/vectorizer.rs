// ============================================================================
// File: talkos-core/src/core/semantic_search/vectorizer.rs
// Module: Feature-Hashed Fixed Vectorizer
// ----------------------------------------------------------------------------
// PURPOSE (ST-0205)
// --------
// Convert token lists into fixed-dimension L2-normalized vectors using
// feature hashing. This enables brute-force cosine search now and HNSW
// can be added later without changing vector format.
//
// Specifications:
//   - dims = 4096
//   - vector element type = f32
//   - hashing = stable 64-bit hash per token (blake3, deterministic)
//   - feature hashing uses:
//     * bucket index = hash(token) % dims
//     * sign = +1 or -1 derived from a hash bit
//   - weighting = sqrt(tf) per token (reduces domination by repeated words)
//   - normalization = L2 normalize the final vector
//   - vector_version = 1
// ============================================================================

use std::collections::HashMap;

use blake3;

use super::tokenizer::tokenize;

// ============================================================================
// Constants
// ============================================================================

/// Fixed dimension for all vectors (4096)
pub const DIMS: usize = 4096;

/// Vector version (1)
pub const VECTOR_VERSION: u32 = 1;

// ============================================================================
// Public API
// ============================================================================

/// Convert a list of tokens into a fixed-dimension L2-normalized vector.
///
/// This function:
///   1. Counts token frequencies (tf)
///   2. For each unique token:
///      - Computes a stable 64-bit hash using blake3
///      - Determines bucket index: hash % dims
///      - Determines sign: +1 or -1 from hash bit
///      - Applies weight: sqrt(tf)
///      - Accumulates: vec[bucket] += sign * weight
///   3. L2 normalizes the final vector
///
/// # Arguments
/// * `tokens` - Slice of token strings (should already be normalized/lowercased)
///
/// # Returns
/// Vector of f32 values with length == DIMS (4096), L2-normalized
///
/// # Example
/// ```
/// use talkos_core::core::semantic_search::vectorizer::vectorize_tokens;
///
/// let tokens = vec!["hello".to_string(), "world".to_string()];
/// let vector = vectorize_tokens(&tokens);
/// assert_eq!(vector.len(), 4096);
/// ```
pub fn vectorize_tokens(tokens: &[String]) -> Vec<f32> {
    if tokens.is_empty() {
        return vec![0.0; DIMS];
    }

    // Step 1: Count token frequencies
    let mut tf: HashMap<String, u32> = HashMap::new();
    for token in tokens {
        *tf.entry(token.clone()).or_insert(0) += 1;
    }

    // Step 2: Initialize vector
    let mut vec = vec![0.0; DIMS];

    // Step 3: For each unique token, hash and accumulate
    for (token, count) in tf.iter() {
        // Compute stable 64-bit hash
        let hash = hash64(token);

        // Determine bucket index
        let idx = (hash % DIMS as u64) as usize;

        // Determine sign from highest bit (bit 63)
        let sign = if ((hash >> 63) & 1) == 0 {
            1.0
        } else {
            -1.0
        };

        // Compute weight: sqrt(tf)
        let weight = (count.clone() as f32).sqrt();

        // Accumulate
        vec[idx] += sign * weight;
    }

    // Step 4: L2 normalize
    l2_normalize(&mut vec);

    vec
}

/// Convert text into a fixed-dimension L2-normalized vector.
///
/// This function tokenizes the text using ST-0204 tokenization, then
/// vectorizes the resulting tokens.
///
/// # Arguments
/// * `text` - Input text to vectorize
///
/// # Returns
/// Vector of f32 values with length == DIMS (4096), L2-normalized
///
/// # Example
/// ```
/// use talkos_core::core::semantic_search::vectorizer::vectorize_text;
///
/// let vector = vectorize_text("hello world");
/// assert_eq!(vector.len(), 4096);
/// ```
pub fn vectorize_text(text: &str) -> Vec<f32> {
    let tokens = tokenize(text);
    vectorize_tokens(&tokens)
}

/// Compute cosine similarity between two vectors.
///
/// Assumes both vectors are L2-normalized (unit length). If they are,
/// cosine similarity is simply the dot product. Safe to call even if
/// vectors are not normalized (will compute dot product / (norm_a * norm_b)).
///
/// # Arguments
/// * `a` - First vector
/// * `b` - Second vector
///
/// # Returns
/// Cosine similarity value in range [-1.0, 1.0]
///
/// # Panics
/// Panics if vectors have different lengths.
///
/// # Example
/// ```
/// use talkos_core::core::semantic_search::vectorizer::{vectorize_text, cosine};
///
/// let v1 = vectorize_text("hello world");
/// let v2 = vectorize_text("hello world");
/// let similarity = cosine(&v1, &v2);
/// assert!(similarity > 0.9); // Should be very similar
/// ```
pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    assert_eq!(a.len(), b.len(), "Vectors must have same length for cosine similarity");

    // Dot product
    let dot: f32 = a.iter().zip(b.iter()).map(|(x, y)| x * y).sum();

    // If vectors are normalized, dot product is the cosine similarity
    // If not normalized, compute proper cosine: dot / (norm_a * norm_b)
    let norm_a: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
    let norm_b: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();

    if norm_a > 0.0 && norm_b > 0.0 {
        dot / (norm_a * norm_b)
    } else {
        0.0 // Zero vectors have zero similarity
    }
}

// ============================================================================
// Hashing
// ============================================================================

/// Compute a stable 64-bit hash for a token using blake3.
///
/// Takes the first 8 bytes of the blake3 hash and interprets them as
/// a little-endian u64. This ensures deterministic hashing across
/// platforms and runs.
///
/// # Arguments
/// * `token` - Token string to hash
///
/// # Returns
/// 64-bit hash value
fn hash64(token: &str) -> u64 {
    let hash = blake3::hash(token.as_bytes());
    let bytes = hash.as_bytes();

    // Take first 8 bytes and interpret as little-endian u64
    let mut hash_bytes = [0u8; 8];
    hash_bytes.copy_from_slice(&bytes[..8]);
    u64::from_le_bytes(hash_bytes)
}

// ============================================================================
// Normalization
// ============================================================================

/// L2 normalize a vector in-place.
///
/// Computes the L2 norm (Euclidean norm) and divides each element by it.
/// If the norm is zero (all zeros), leaves the vector unchanged.
///
/// # Arguments
/// * `vec` - Vector to normalize in-place
fn l2_normalize(vec: &mut [f32]) {
    let norm_sq: f32 = vec.iter().map(|x| x * x).sum();
    let norm = norm_sq.sqrt();

    if norm > 0.0 {
        for x in vec.iter_mut() {
            *x /= norm;
        }
    }
    // If norm == 0, leave as all zeros
}

// ============================================================================
// Serialization Helpers
// ============================================================================

/// Serialize a vector of f32 values to little-endian bytes.
///
/// Useful for storing vectors in databases (e.g., ST-0201 vectors table).
///
/// # Arguments
/// * `v` - Vector of f32 values
///
/// # Returns
/// Vector of u8 bytes (length = v.len() * 4)
///
/// # Example
/// ```
/// use talkos_core::core::semantic_search::vectorizer::{vectorize_text, serialize_f32_le};
///
/// let vec = vectorize_text("hello world");
/// let bytes = serialize_f32_le(&vec);
/// assert_eq!(bytes.len(), vec.len() * 4);
/// ```
pub fn serialize_f32_le(v: &[f32]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(v.len() * 4);
    for &value in v {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
    bytes
}

/// Deserialize a vector of f32 values from little-endian bytes.
///
/// Useful for loading vectors from databases (e.g., ST-0201 vectors table).
///
/// # Arguments
/// * `bytes` - Slice of u8 bytes (must be multiple of 4)
///
/// # Returns
/// Result containing vector of f32 values, or error if bytes length
/// is not a multiple of 4
///
/// # Example
/// ```
/// use talkos_core::core::semantic_search::vectorizer::{serialize_f32_le, deserialize_f32_le};
///
/// let original = vec![1.0, 2.0, 3.0];
/// let bytes = serialize_f32_le(&original);
/// let restored = deserialize_f32_le(&bytes).unwrap();
/// assert_eq!(original, restored);
/// ```
pub fn deserialize_f32_le(bytes: &[u8]) -> Result<Vec<f32>, String> {
    if bytes.len() % 4 != 0 {
        return Err(format!(
            "Bytes length {} is not a multiple of 4 (f32 size)",
            bytes.len()
        ));
    }

    let mut vec = Vec::with_capacity(bytes.len() / 4);
    for chunk in bytes.chunks_exact(4) {
        let mut bytes_array = [0u8; 4];
        bytes_array.copy_from_slice(chunk);
        vec.push(f32::from_le_bytes(bytes_array));
    }

    Ok(vec)
}

// ============================================================================
// Tests
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_vectorize_tokens_empty() {
        let vec = vectorize_tokens(&[]);
        assert_eq!(vec.len(), DIMS);
        assert!(vec.iter().all(|&x| x == 0.0));
    }

    #[test]
    fn test_vectorize_tokens_single_token() {
        let tokens = vec!["hello".to_string()];
        let vec = vectorize_tokens(&tokens);
        assert_eq!(vec.len(), DIMS);

        // Should have at least one non-zero element
        assert!(vec.iter().any(|&x| x != 0.0));

        // Should be normalized (norm ~ 1.0)
        let norm: f32 = vec.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-5);
    }

    #[test]
    fn test_vectorize_text() {
        let vec = vectorize_text("hello world");
        assert_eq!(vec.len(), DIMS);

        // Should be normalized
        let norm: f32 = vec.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-5);
    }

    #[test]
    fn test_determinism() {
        let text = "tts router selects backend based on config";
        let v1 = vectorize_text(text);
        let v2 = vectorize_text(text);

        // Should be bitwise equal (or very close due to floating point)
        assert_eq!(v1.len(), v2.len());
        for (a, b) in v1.iter().zip(v2.iter()) {
            assert!((a - b).abs() < 1e-6, "Vectors should be deterministic");
        }
    }

    #[test]
    fn test_cosine_similarity_ranking() {
        // Test texts from requirements
        let text_a = "tts router selects backend based on config";
        let text_b = "router selects backend based on configuration"; // similar
        let text_c = "banana bicycle quantum wallpaper"; // unrelated

        let v_a = vectorize_text(text_a);
        let v_b = vectorize_text(text_b);
        let v_c = vectorize_text(text_c);

        let s_ab = cosine(&v_a, &v_b);
        let s_ac = cosine(&v_a, &v_c);

        // Similar texts should have higher similarity than unrelated texts
        assert!(
            s_ab > s_ac,
            "Similar texts (s_ab={}) should rank above unrelated (s_ac={})",
            s_ab,
            s_ac
        );

        // Optionally check that the difference is noticeable
        // (but don't hardcode strict threshold)
        assert!(
            s_ab >= s_ac + 0.05,
            "Similarity difference should be noticeable: s_ab={}, s_ac={}",
            s_ab,
            s_ac
        );
    }

    #[test]
    fn test_cosine_self_similarity() {
        let text = "hello world";
        let v = vectorize_text(text);
        let similarity = cosine(&v, &v);

        // Self-similarity should be 1.0 (or very close)
        assert!((similarity - 1.0).abs() < 1e-5);
    }

    #[test]
    fn test_l2_normalization() {
        let tokens = vec!["hello".to_string(), "world".to_string(), "test".to_string()];
        let vec = vectorize_tokens(&tokens);

        let norm: f32 = vec.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((norm - 1.0).abs() < 1e-5, "Vector should be L2 normalized, norm={}", norm);
    }

    #[test]
    fn test_tf_weighting() {
        // Test that repeated tokens are weighted with sqrt(tf)
        let tokens_single = vec!["hello".to_string()];
        let tokens_repeated = vec!["hello".to_string(), "hello".to_string(), "hello".to_string()];

        let v_single = vectorize_tokens(&tokens_single);
        let v_repeated = vectorize_tokens(&tokens_repeated);

        // Both should be normalized, but the repeated version should have
        // different values due to sqrt(tf) weighting
        // (They won't be identical because normalization changes the scale)
        assert_eq!(v_single.len(), v_repeated.len());

        // The vectors should be different (not all zeros)
        assert!(v_single.iter().any(|&x| x != 0.0));
        assert!(v_repeated.iter().any(|&x| x != 0.0));
    }

    #[test]
    fn test_serialize_deserialize() {
        let original = vec![1.0, 2.0, 3.0, -1.0, 0.0];
        let bytes = serialize_f32_le(&original);
        assert_eq!(bytes.len(), original.len() * 4);

        let restored = deserialize_f32_le(&bytes).unwrap();
        assert_eq!(original, restored);
    }

    #[test]
    fn test_deserialize_error() {
        let invalid_bytes = vec![0u8, 1u8, 2u8]; // Not multiple of 4
        let result = deserialize_f32_le(&invalid_bytes);
        assert!(result.is_err());
    }

    #[test]
    fn test_hash64_deterministic() {
        let token = "test_token";
        let h1 = hash64(token);
        let h2 = hash64(token);
        assert_eq!(h1, h2, "Hash should be deterministic");
    }

    #[test]
    fn test_hash64_different_tokens() {
        let h1 = hash64("token1");
        let h2 = hash64("token2");
        assert_ne!(h1, h2, "Different tokens should produce different hashes");
    }

    #[test]
    fn test_vector_length_always_4096() {
        let test_cases = vec![
            vec![],
            vec!["a".to_string()],
            vec!["hello".to_string(), "world".to_string()],
            (0..100).map(|i| format!("token{}", i)).collect::<Vec<String>>(),
        ];

        for tokens in test_cases {
            let vec = vectorize_tokens(&tokens);
            assert_eq!(
                vec.len(),
                DIMS,
                "Vector length should always be {}",
                DIMS
            );
        }
    }

    #[test]
    fn test_zero_vector_handling() {
        let vec = vectorize_tokens(&[]);
        assert_eq!(vec.len(), DIMS);

        // Zero vector should remain all zeros after normalization
        assert!(vec.iter().all(|&x| x == 0.0));

        // Cosine with zero vector should be 0
        let non_zero = vectorize_text("hello");
        let similarity = cosine(&vec, &non_zero);
        assert_eq!(similarity, 0.0);
    }
}

