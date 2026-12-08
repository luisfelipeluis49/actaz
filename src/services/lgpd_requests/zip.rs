use std::io::{Error, ErrorKind, Write};

use flate2::write::DeflateEncoder;
use flate2::{Compression, Crc};

const MAX_ZIP_UNCOMPRESSED_BYTES: usize = 64 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 1024;

fn validate_entry_name(name: &str) -> std::io::Result<()> {
    if name.is_empty()
        || name.len() > u16::MAX as usize
        || name.contains('/')
        || name.contains('\\')
        || name.contains("..")
    {
        return Err(Error::new(ErrorKind::InvalidInput, "invalid zip entry name"));
    }
    Ok(())
}

/// Builds a standard PKZIP archive from `(filename, bytes)` pairs using Deflate compression.
pub fn build_zip(entries: &[(&str, &[u8])]) -> std::io::Result<Vec<u8>> {
    if entries.len() > MAX_ZIP_ENTRIES {
        return Err(Error::new(ErrorKind::InvalidInput, "too many zip entries"));
    }
    let mut total_uncompressed: usize = 0;
    for &(name, data) in entries {
        validate_entry_name(name)?;
        total_uncompressed = total_uncompressed
            .checked_add(data.len())
            .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "zip size overflow"))?;
        if total_uncompressed > MAX_ZIP_UNCOMPRESSED_BYTES || data.len() > u32::MAX as usize {
            return Err(Error::new(ErrorKind::InvalidInput, "zip archive exceeds max size"));
        }
    }

    let mut out = Vec::new();
    let mut central = Vec::new();

    for &(name, data) in entries {
        let name_bytes = name.as_bytes();
        let mut crc = Crc::new();
        crc.update(data);
        let crc32 = crc.sum();

        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        encoder.write_all(data)?;
        let compressed = encoder.finish()?;
        let comp_len = u32::try_from(compressed.len())
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "compressed entry exceeds u32"))?;
        let uncomp_len = u32::try_from(data.len())
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "uncompressed entry exceeds u32"))?;
        let local_offset = u32::try_from(out.len())
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "zip archive exceeds u32 offset"))?;
        let name_len = u16::try_from(name_bytes.len())
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "zip entry name exceeds u16"))?;

        let flags: u16 = 0x0800; // UTF-8 filename encoding
        let method: u16 = 8; // Deflate

        // Local file header (30 bytes + name)
        out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        out.extend_from_slice(&flags.to_le_bytes());
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0x5421_u16.to_le_bytes()); // mod date (2022-01-01)
        out.extend_from_slice(&crc32.to_le_bytes());
        out.extend_from_slice(&comp_len.to_le_bytes());
        out.extend_from_slice(&uncomp_len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(&compressed);

        // Central directory header (46 bytes + name)
        central.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        central.extend_from_slice(&20_u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        central.extend_from_slice(&flags.to_le_bytes());
        central.extend_from_slice(&method.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes()); // mod time
        central.extend_from_slice(&0x5421_u16.to_le_bytes()); // mod date
        central.extend_from_slice(&crc32.to_le_bytes());
        central.extend_from_slice(&comp_len.to_le_bytes());
        central.extend_from_slice(&uncomp_len.to_le_bytes());
        central.extend_from_slice(&name_len.to_le_bytes());
        central.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        central.extend_from_slice(&0_u16.to_le_bytes()); // comment len
        central.extend_from_slice(&0_u16.to_le_bytes()); // disk number
        central.extend_from_slice(&0_u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0_u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&local_offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let central_offset =
        u32::try_from(out.len()).map_err(|_| Error::new(ErrorKind::InvalidInput, "zip central offset exceeds u32"))?;
    let central_size = u32::try_from(central.len())
        .map_err(|_| Error::new(ErrorKind::InvalidInput, "zip central size exceeds u32"))?;
    let count =
        u16::try_from(entries.len()).map_err(|_| Error::new(ErrorKind::InvalidInput, "zip entry count exceeds u16"))?;
    out.extend_from_slice(&central);

    // End of central directory record (22 bytes)
    out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // disk
    out.extend_from_slice(&0_u16.to_le_bytes()); // central dir disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&central_size.to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // comment len

    Ok(out)
}
