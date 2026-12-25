//! Unpacks gzip replies of MNI courts within a size cap, keeping what is readable of a broken one (#457).

use std::io::Read;

use flate2::read::GzDecoder;

use crate::services::court_filing::mni_reply::salvage_from_http_bytes_or;
use crate::services::court_filing::mni_send::MniTransportError;

pub(super) fn is_gzip_encoded(content_encoding: Option<&str>) -> bool {
    content_encoding.is_some_and(|enc| enc.split(',').any(|p| p.trim().eq_ignore_ascii_case("gzip")))
}

/// Unpacks as much of `raw` as possible, up to `max_bytes`. The error is `None` for a complete
/// reply; a cut, damaged or oversized one still gives back every byte read before the problem.
pub(super) fn gunzip_capped(raw: &[u8], max_bytes: usize) -> (Vec<u8>, Option<MniTransportError>) {
    let mut decoder = GzDecoder::new(raw).take((max_bytes as u64).saturating_add(1));
    let mut out = Vec::new();
    let read = decoder.read_to_end(&mut out);
    if out.len() > max_bytes {
        out.truncate(max_bytes);
        return (out, Some(MniTransportError::ResponseTooLarge));
    }
    (out, read.err().map(|_| MniTransportError::UnreadableReply))
}

pub(super) fn decompress_gzip_reply(
    content_type: Option<&str>,
    raw_body: &[u8],
    max_bytes: usize,
) -> Result<Vec<u8>, MniTransportError> {
    let (out, problem) = gunzip_capped(raw_body, max_bytes);
    let Some(err) = problem else {
        return Ok(out);
    };
    let code = match err {
        MniTransportError::ResponseTooLarge => "court_reply_too_large",
        _ => "unreadable_court_reply",
    };
    Err(salvage_from_http_bytes_or(content_type, &out, code, err))
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use flate2::{Compression, write::GzEncoder};

    use super::*;

    fn packed(size: usize) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::best());
        encoder.write_all(&vec![b'a'; size]).expect("write");
        encoder.finish().expect("finish")
    }

    /// A small reply can unpack to gigabytes, so the cap must apply to the unpacked bytes.
    #[test]
    fn unpacking_stops_at_the_cap() {
        let (whole, problem) = gunzip_capped(&packed(1_000), 1_000);
        assert!(whole.len() == 1_000 && problem.is_none());
        let bomb = packed(5_000_000);
        assert!(bomb.len() < 10_000);
        let (cut, problem) = gunzip_capped(&bomb, 1_000);
        assert_eq!(cut.len(), 1_000);
        assert!(matches!(problem, Some(MniTransportError::ResponseTooLarge)));
        assert!(decompress_gzip_reply(None, &bomb, 1_000).is_err());
    }
}
