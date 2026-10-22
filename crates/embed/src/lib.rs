//! Text embeddings behind one small trait, so the research and proposals
//! cores can compare notes by meaning without depending on the app or
//! loading a model in tests.
//!
//! The app adapts its Model2Vec embedder (potion-base-8M, the model's raw
//! 256 numbers, not the swarm's projection) to [`Embed`]. Tests use
//! [`HashEmbed`], which needs no model and always gives the same vectors.

/// A text embedder.
pub trait Embed: Send + Sync {
    /// The text's vector, or `None` while the model is loading or when it
    /// can't be had; callers then fall back to words alone.
    fn embed(&self, text: &str) -> Option<Vec<f32>>;
    /// The length of every vector `embed` returns.
    fn dims(&self) -> usize;
}

/// Cosine similarity in [-1, 1]; 0 when either vector is zero or their
/// lengths differ.
pub fn cosine(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    let (mut dot, mut aa, mut bb) = (0.0f64, 0.0f64, 0.0f64);
    for (x, y) in a.iter().zip(b) {
        let (x, y) = (*x as f64, *y as f64);
        dot += x * y;
        aa += x * x;
        bb += y * y;
    }
    if aa <= 1e-18 || bb <= 1e-18 {
        return 0.0;
    }
    (dot / (aa.sqrt() * bb.sqrt())).clamp(-1.0, 1.0) as f32
}

/// A test embedder: each lowercase word adds ±1 to a few hashed slots, and
/// the sum is scaled to length 1. Texts that share words score higher; the
/// same text always gives the same vector, on every machine.
#[derive(Debug, Clone, Copy)]
pub struct HashEmbed {
    pub dims: usize,
}

impl Default for HashEmbed {
    fn default() -> Self {
        HashEmbed { dims: 256 }
    }
}

impl Embed for HashEmbed {
    fn embed(&self, text: &str) -> Option<Vec<f32>> {
        let mut v = vec![0.0f32; self.dims.max(1)];
        let words = text
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(str::to_lowercase);
        for word in words {
            let h = fnv1a64(word.as_bytes());
            for k in 0..3u64 {
                let bits = splitmix(h ^ k);
                let slot = (bits % v.len() as u64) as usize;
                v[slot] += if bits >> 63 == 0 { 1.0 } else { -1.0 };
            }
        }
        let len = v.iter().map(|x| x * x).sum::<f32>().sqrt();
        if len > 1e-9 {
            for x in &mut v {
                *x /= len;
            }
        }
        Some(v)
    }

    fn dims(&self) -> usize {
        self.dims.max(1)
    }
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn splitmix(mut x: u64) -> u64 {
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    x ^ (x >> 31)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_embed_is_deterministic_and_unit_length() {
        let e = HashEmbed::default();
        let a = e.embed("Neural networks learn representations").unwrap();
        assert_eq!(a, e.embed("Neural networks learn representations").unwrap());
        assert_eq!(a.len(), e.dims());
        let len = a.iter().map(|x| x * x).sum::<f32>().sqrt();
        assert!((len - 1.0).abs() < 1e-5, "{len}");
        // Case and punctuation do not matter.
        assert_eq!(a, e.embed("neural, NETWORKS learn: representations!").unwrap());
    }

    #[test]
    fn shared_words_score_higher_than_unrelated_text() {
        let e = HashEmbed::default();
        let base = e.embed("forest soil fungi share nutrients between trees").unwrap();
        let near = e.embed("fungi in forest soil move nutrients to trees").unwrap();
        let far = e.embed("compiler register allocation uses graph colouring").unwrap();
        assert!(cosine(&base, &near) > cosine(&base, &far) + 0.3);
        assert!((cosine(&base, &base) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn cosine_is_zero_for_zero_vectors_and_mismatched_lengths() {
        assert_eq!(cosine(&[0.0, 0.0], &[1.0, 0.0]), 0.0);
        assert_eq!(cosine(&[1.0, 0.0], &[1.0, 0.0, 0.0]), 0.0);
        assert_eq!(cosine(&[], &[]), 0.0);
        assert_eq!(cosine(&[1.0, 0.0], &[-1.0, 0.0]), -1.0);
        // Empty text embeds to the zero vector, which matches nothing.
        let e = HashEmbed::default();
        let empty = e.embed("").unwrap();
        assert_eq!(cosine(&empty, &e.embed("anything").unwrap()), 0.0);
    }
}
