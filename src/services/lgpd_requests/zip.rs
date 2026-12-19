use std::io::{Error, ErrorKind, Write};

use flate2::write::DeflateEncoder;
use flate2::{Compression, Crc};

const MAX_ZIP_UNCOMPRESSED_BYTES: usize = 64 * 1024 * 1024;
const MAX_ZIP_ENTRIES: usize = 1024;
const FLAGS_UTF8_NAME: u16 = 0x0800; // UTF-8 filename encoding
const METHOD_DEFLATE: u16 = 8; // Deflate

/// The fields shared by an entry's local file header and its central directory header.
struct EntryHeader<'a> {
    name: &'a [u8],
    name_len: u16,
    crc32: u32,
    comp_len: u32,
    uncomp_len: u32,
    local_offset: u32,
}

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
    check_entries(entries)?;

    let mut out = Vec::new();
    let mut central = Vec::new();
    for &(name, data) in entries {
        write_entry(&mut out, &mut central, name, data)?;
    }
    finish_archive(out, &central, entries.len())
}

fn check_entries(entries: &[(&str, &[u8])]) -> std::io::Result<()> {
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
    Ok(())
}

/// Appends one entry's local record to `out` and its central directory record to `central`.
fn write_entry(out: &mut Vec<u8>, central: &mut Vec<u8>, name: &str, data: &[u8]) -> std::io::Result<()> {
    let name_bytes = name.as_bytes();
    let mut crc = Crc::new();
    crc.update(data);
    let crc32 = crc.sum();

    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data)?;
    let compressed = encoder.finish()?;
    let header = EntryHeader {
        name: name_bytes,
        name_len: u16::try_from(name_bytes.len())
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "zip entry name exceeds u16"))?,
        crc32,
        comp_len: u32::try_from(compressed.len())
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "compressed entry exceeds u32"))?,
        uncomp_len: u32::try_from(data.len())
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "uncompressed entry exceeds u32"))?,
        local_offset: u32::try_from(out.len())
            .map_err(|_| Error::new(ErrorKind::InvalidInput, "zip archive exceeds u32 offset"))?,
    };

    write_local_header(out, &header);
    out.extend_from_slice(&compressed);
    write_central_header(central, &header);
    Ok(())
}

fn write_local_header(out: &mut Vec<u8>, h: &EntryHeader<'_>) {
    // Local file header (30 bytes + name)
    out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
    out.extend_from_slice(&20_u16.to_le_bytes()); // version needed
    out.extend_from_slice(&FLAGS_UTF8_NAME.to_le_bytes());
    out.extend_from_slice(&METHOD_DEFLATE.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // mod time
    out.extend_from_slice(&0x5421_u16.to_le_bytes()); // mod date (2022-01-01)
    out.extend_from_slice(&h.crc32.to_le_bytes());
    out.extend_from_slice(&h.comp_len.to_le_bytes());
    out.extend_from_slice(&h.uncomp_len.to_le_bytes());
    out.extend_from_slice(&h.name_len.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // extra len
    out.extend_from_slice(h.name);
}

fn write_central_header(central: &mut Vec<u8>, h: &EntryHeader<'_>) {
    // Central directory header (46 bytes + name)
    central.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
    central.extend_from_slice(&20_u16.to_le_bytes()); // version made by
    central.extend_from_slice(&20_u16.to_le_bytes()); // version needed
    central.extend_from_slice(&FLAGS_UTF8_NAME.to_le_bytes());
    central.extend_from_slice(&METHOD_DEFLATE.to_le_bytes());
    central.extend_from_slice(&0_u16.to_le_bytes()); // mod time
    central.extend_from_slice(&0x5421_u16.to_le_bytes()); // mod date
    central.extend_from_slice(&h.crc32.to_le_bytes());
    central.extend_from_slice(&h.comp_len.to_le_bytes());
    central.extend_from_slice(&h.uncomp_len.to_le_bytes());
    central.extend_from_slice(&h.name_len.to_le_bytes());
    central.extend_from_slice(&0_u16.to_le_bytes()); // extra len
    central.extend_from_slice(&0_u16.to_le_bytes()); // comment len
    central.extend_from_slice(&0_u16.to_le_bytes()); // disk number
    central.extend_from_slice(&0_u16.to_le_bytes()); // internal attrs
    central.extend_from_slice(&0_u32.to_le_bytes()); // external attrs
    central.extend_from_slice(&h.local_offset.to_le_bytes());
    central.extend_from_slice(h.name);
}

/// Appends the central directory and the end-of-central-directory record to the local records.
fn finish_archive(mut out: Vec<u8>, central: &[u8], entry_count: usize) -> std::io::Result<Vec<u8>> {
    let central_offset =
        u32::try_from(out.len()).map_err(|_| Error::new(ErrorKind::InvalidInput, "zip central offset exceeds u32"))?;
    let central_size = u32::try_from(central.len())
        .map_err(|_| Error::new(ErrorKind::InvalidInput, "zip central size exceeds u32"))?;
    let count =
        u16::try_from(entry_count).map_err(|_| Error::new(ErrorKind::InvalidInput, "zip entry count exceeds u16"))?;
    out.extend_from_slice(central);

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
