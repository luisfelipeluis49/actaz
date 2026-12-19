/// Sniffs file type from magic bytes. The client-provided name and MIME header are ignored.
pub fn sniff_mime(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"%PDF-") {
        Some("application/pdf")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else {
        None
    }
}

/// Sniffs multimodal attachment types from magic bytes. `declared_mime` is only used to
/// disambiguate shared container formats (ISO-BMFF, EBML/WebM, MPEG audio) after magic-byte verification.
pub fn sniff_multimodal_mime(bytes: &[u8], declared_mime: Option<&str>) -> Option<&'static str> {
    if let Some(mime) = sniff_mime(bytes) {
        return Some(mime);
    }
    let declared = declared_mime.map(|m| m.split(';').next().unwrap_or(m).trim().to_ascii_lowercase());
    let declared_ref = declared.as_deref();

    sniff_riff_ogg_mpeg(bytes, declared_ref)
        .or_else(|| sniff_iso_bmff(bytes, declared_ref))
        .or_else(|| sniff_ebml(bytes, declared_ref))
}

fn sniff_riff_ogg_mpeg(bytes: &[u8], declared_ref: Option<&str>) -> Option<&'static str> {
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE" {
        return Some("audio/wav");
    }
    if bytes.starts_with(b"OggS") {
        return Some("audio/ogg");
    }
    if bytes.starts_with(b"ID3") || (bytes.len() >= 2 && bytes[0] == 0xff && (bytes[1] & 0xe0) == 0xe0) {
        return if declared_ref == Some("audio/mp3") {
            Some("audio/mp3")
        } else {
            Some("audio/mpeg")
        };
    }
    None
}

fn sniff_iso_bmff(bytes: &[u8], declared_ref: Option<&str>) -> Option<&'static str> {
    if bytes.len() < 12 || &bytes[4..8] != b"ftyp" {
        return None;
    }
    let brand = &bytes[8..12];
    if matches!(brand, b"heic" | b"heix" | b"heim" | b"heis") {
        return Some("image/heic");
    }
    if matches!(brand, b"mif1" | b"msf1") {
        return if declared_ref == Some("image/heif") {
            Some("image/heif")
        } else {
            Some("image/heic")
        };
    }
    if brand == b"M4A " {
        return Some("audio/m4a");
    }
    if matches!(brand, b"mp41" | b"mp42" | b"isom" | b"avc1") {
        return if declared_ref == Some("audio/m4a") {
            Some("audio/m4a")
        } else {
            Some("video/mp4")
        };
    }
    None
}

fn sniff_ebml(bytes: &[u8], declared_ref: Option<&str>) -> Option<&'static str> {
    if !bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]) {
        return None;
    }
    let header = &bytes[..bytes.len().min(64)];
    if !header.windows(4).any(|w| w == b"webm") {
        return None;
    }
    if declared_ref == Some("video/webm") {
        Some("video/webm")
    } else {
        Some("audio/webm")
    }
}
