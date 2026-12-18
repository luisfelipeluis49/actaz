use sha2::{Digest, Sha256};

use crate::services::agents::LlmError;

/// Maximum characters per RAG chunk (~300 Portuguese tokens, well below `gemini-embedding-001`'s 2,048-token limit).
pub const CHUNK_MAX_CHARS: usize = 1200;
/// Character overlap between consecutive chunks to preserve context across boundaries.
pub const CHUNK_OVERLAP_CHARS: usize = 200;

/// Splits text into overlapping UTF-8-safe chunks, preferring whitespace boundaries.
pub fn chunk_text(raw: &str) -> Vec<String> {
    let normalized = raw.replace("\r\n", "\n");
    let trimmed = normalized.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }

    let chars: Vec<(usize, char)> = trimmed.char_indices().collect();
    let total_chars = chars.len();
    if total_chars <= CHUNK_MAX_CHARS {
        return vec![trimmed.to_string()];
    }

    chunk_windows(trimmed, &chars)
}

/// Overlapping windows over `chars` (the `char_indices` of `trimmed`), whitespace-trimmed.
fn chunk_windows(trimmed: &str, chars: &[(usize, char)]) -> Vec<String> {
    let total_chars = chars.len();
    let mut chunks = Vec::new();
    let mut start_idx = 0;

    while start_idx < total_chars {
        let end_idx = window_end(chars, start_idx);
        let start_byte = chars[start_idx].0;
        let end_byte = chars.get(end_idx).map_or(trimmed.len(), |&(byte, _)| byte);
        let slice = trimmed[start_byte..end_byte].trim();
        if !slice.is_empty() {
            chunks.push(slice.to_string());
        }
        if end_idx >= total_chars {
            break;
        }
        start_idx = next_window_start(chars, start_idx, end_idx);
    }

    chunks
}

fn next_window_start(chars: &[(usize, char)], start_idx: usize, end_idx: usize) -> usize {
    let next_start = end_idx.saturating_sub(CHUNK_OVERLAP_CHARS);
    let mut next = if next_start <= start_idx { end_idx } else { next_start };
    while next < chars.len() && chars[next].1.is_whitespace() {
        next += 1;
    }
    next
}

/// End of the chunk window starting at `start_idx`, preferring a whitespace break in its second half.
fn window_end(chars: &[(usize, char)], start_idx: usize) -> usize {
    let total_chars = chars.len();
    let end_idx = (start_idx + CHUNK_MAX_CHARS).min(total_chars);
    if end_idx >= total_chars {
        return end_idx;
    }
    let min_break = start_idx + (CHUNK_MAX_CHARS / 2);
    (min_break..end_idx)
        .rev()
        .find(|&i| chars[i].1.is_whitespace())
        .unwrap_or(end_idx)
}

/// Computes lowercase SHA-256 hex digest for idempotent indexing.
pub fn content_sha256(text: &str) -> String {
    hex::encode(Sha256::digest(text.as_bytes()))
}

/// L2-normalizes an embedding vector so cosine distance and inner product agree across truncated widths.
pub fn normalize_l2(values: &[f32]) -> Result<Vec<f32>, LlmError> {
    if values.is_empty() {
        return Err(LlmError::InvalidEmbedding);
    }
    let mut sum_sq = 0.0_f64;
    for &v in values {
        if !v.is_finite() {
            return Err(LlmError::InvalidEmbedding);
        }
        let vf = f64::from(v);
        sum_sq += vf * vf;
    }
    let norm = sum_sq.sqrt();
    if !norm.is_finite() || norm <= 0.0 {
        return Err(LlmError::InvalidEmbedding);
    }
    Ok(values.iter().map(|&v| (f64::from(v) / norm) as f32).collect())
}

/// Formats a slice of finite `f32` values as a pgvector literal (`[v0,v1,...]`).
pub fn format_pgvector(values: &[f32]) -> String {
    let mut out = String::with_capacity(values.len() * 12 + 2);
    out.push('[');
    for (idx, v) in values.iter().enumerate() {
        if idx > 0 {
            out.push(',');
        }
        out.push_str(&format!("{v:.8}"));
    }
    out.push(']');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_text_splits_with_overlap_and_handles_unicode() {
        let short = "   olá mundo   ";
        assert_eq!(chunk_text(short), vec!["olá mundo"]);
        assert!(chunk_text("   \n\t  ").is_empty());

        let long = "ação ".repeat(600);
        let chunks = chunk_text(&long);
        assert!(chunks.len() >= 2);
        assert!(chunks.iter().all(|c| c.chars().count() <= CHUNK_MAX_CHARS));
    }

    #[test]
    fn normalize_l2_produces_unit_vector_and_rejects_zero() {
        assert_eq!(normalize_l2(&[0.0, 0.0]), Err(LlmError::InvalidEmbedding));
        assert_eq!(normalize_l2(&[]), Err(LlmError::InvalidEmbedding));
        let norm = normalize_l2(&[3.0, 4.0]).expect("valid");
        assert!((norm[0] - 0.6).abs() < 1e-5);
        assert!((norm[1] - 0.8).abs() < 1e-5);
    }
}
