use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;
const RT_VERSION: u32 = 16;

/// Cap resource section reads so pathological binaries never blow RAM.
const MAX_RSRC_READ_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeSubsystem {
    WindowsGui,
    WindowsCui,
    Other(u16),
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct VersionStrings {
    pub product_name: Option<String>,
    pub file_description: Option<String>,
    pub file_version: Option<String>,
}

impl VersionStrings {
    pub fn preferred_display_name(&self) -> Option<&str> {
        self.product_name
            .as_deref()
            .filter(|s| is_useful_name(s))
            .or_else(|| {
                self.file_description
                    .as_deref()
                    .filter(|s| is_useful_name(s))
            })
    }

    pub fn has_any(&self) -> bool {
        self.product_name.is_some()
            || self.file_description.is_some()
            || self.file_version.is_some()
    }
}

fn is_useful_name(s: &str) -> bool {
    let t = s.trim();
    t.len() >= 2 && !t.eq_ignore_ascii_case("application") && !t.eq_ignore_ascii_case("TODO")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeMetadata {
    pub subsystem: PeSubsystem,
    pub has_icon_resource: bool,
    pub version: VersionStrings,
}

#[derive(Clone, Copy, Debug)]
struct SectionHeader {
    virtual_address: u32,
    virtual_size: u32,
    raw_size: u32,
    raw_offset: u32,
}

/// Inspects a Windows PE executable on disk without executing it.
/// Reads only the PE headers and (if present) the `.rsrc` section.
pub fn inspect_pe_file(path: &Path) -> Option<PeMetadata> {
    let mut file = File::open(path).ok()?;
    let mut header_buf = vec![0u8; 4096];
    let n = file.read(&mut header_buf).ok()?;
    header_buf.truncate(n);

    let parsed = parse_pe_headers(&header_buf)?;
    let (rsrc_rva, rsrc_size) = match parsed.resource_dir {
        Some((rva, size)) if rva != 0 && size != 0 => (rva, size),
        _ => {
            return Some(PeMetadata {
                subsystem: parsed.subsystem,
                has_icon_resource: false,
                version: VersionStrings::default(),
            });
        }
    };

    let section = parsed
        .sections
        .iter()
        .find(|s| {
            let span = s.virtual_size.max(s.raw_size);
            rsrc_rva >= s.virtual_address && rsrc_rva < s.virtual_address.saturating_add(span)
        })
        .copied();

    let Some(sec) = section else {
        return Some(PeMetadata {
            subsystem: parsed.subsystem,
            has_icon_resource: false,
            version: VersionStrings::default(),
        });
    };

    let delta = rsrc_rva.saturating_sub(sec.virtual_address);
    let file_offset = sec.raw_offset.saturating_add(delta) as u64;
    let avail = sec.raw_size.saturating_sub(delta) as usize;
    let to_read = (rsrc_size as usize).min(avail).min(MAX_RSRC_READ_BYTES);
    if to_read < 16 {
        return Some(PeMetadata {
            subsystem: parsed.subsystem,
            has_icon_resource: false,
            version: VersionStrings::default(),
        });
    }

    file.seek(SeekFrom::Start(file_offset)).ok()?;
    let mut rsrc_buf = vec![0u8; to_read];
    let read_len = read_up_to(&mut file, &mut rsrc_buf).ok()?;
    rsrc_buf.truncate(read_len);

    let (has_icon_resource, version) = parse_rsrc(&rsrc_buf, rsrc_rva);
    Some(PeMetadata {
        subsystem: parsed.subsystem,
        has_icon_resource,
        version,
    })
}

/// Pure slice-based entry point used directly by offline unit tests.
pub fn inspect_pe_bytes(data: &[u8]) -> Option<PeMetadata> {
    let parsed = parse_pe_headers(data)?;
    let Some((rsrc_rva, rsrc_size)) = parsed.resource_dir else {
        return Some(PeMetadata {
            subsystem: parsed.subsystem,
            has_icon_resource: false,
            version: VersionStrings::default(),
        });
    };
    if rsrc_rva == 0 || rsrc_size == 0 {
        return Some(PeMetadata {
            subsystem: parsed.subsystem,
            has_icon_resource: false,
            version: VersionStrings::default(),
        });
    }
    let Some(sec) = parsed.sections.iter().find(|s| {
        let span = s.virtual_size.max(s.raw_size);
        rsrc_rva >= s.virtual_address && rsrc_rva < s.virtual_address.saturating_add(span)
    }) else {
        return Some(PeMetadata {
            subsystem: parsed.subsystem,
            has_icon_resource: false,
            version: VersionStrings::default(),
        });
    };

    let delta = rsrc_rva.saturating_sub(sec.virtual_address);
    let start = sec.raw_offset.saturating_add(delta) as usize;
    let end = start
        .saturating_add((rsrc_size as usize).min(MAX_RSRC_READ_BYTES))
        .min(data.len());
    if start >= end {
        return Some(PeMetadata {
            subsystem: parsed.subsystem,
            has_icon_resource: false,
            version: VersionStrings::default(),
        });
    }
    let (has_icon_resource, version) = parse_rsrc(&data[start..end], rsrc_rva);
    Some(PeMetadata {
        subsystem: parsed.subsystem,
        has_icon_resource,
        version,
    })
}

fn read_up_to(file: &mut File, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut total = 0;
    while total < buf.len() {
        let n = file.read(&mut buf[total..])?;
        if n == 0 {
            break;
        }
        total += n;
    }
    Ok(total)
}

struct ParsedHeaders {
    subsystem: PeSubsystem,
    resource_dir: Option<(u32, u32)>,
    sections: Vec<SectionHeader>,
}

fn parse_pe_headers(buf: &[u8]) -> Option<ParsedHeaders> {
    if buf.len() < 0x40 || &buf[0..2] != b"MZ" {
        return None;
    }
    let pe_off = read_u32(buf, 0x3C)? as usize;
    if pe_off.checked_add(24)? > buf.len() || &buf[pe_off..pe_off + 4] != b"PE\0\0" {
        return None;
    }

    let coff_off = pe_off + 4;
    let num_sections = read_u16(buf, coff_off + 2)? as usize;
    let opt_size = read_u16(buf, coff_off + 16)? as usize;
    let opt_off = coff_off + 20;
    if opt_off.checked_add(opt_size)? > buf.len() || opt_size < 72 {
        return None;
    }

    let magic = read_u16(buf, opt_off)?;
    let (subsystem_raw, data_dir_off, num_rva_off) = match magic {
        0x10B => (read_u16(buf, opt_off + 68)?, opt_off + 96, opt_off + 92),
        0x20B => (read_u16(buf, opt_off + 68)?, opt_off + 112, opt_off + 108),
        _ => return None,
    };

    let subsystem = match subsystem_raw {
        2 => PeSubsystem::WindowsGui,
        3 => PeSubsystem::WindowsCui,
        other => PeSubsystem::Other(other),
    };

    let num_rva = read_u32(buf, num_rva_off).unwrap_or(0);
    let resource_dir = if num_rva > 2 {
        let rsrc_entry = data_dir_off + 2 * 8;
        match (read_u32(buf, rsrc_entry), read_u32(buf, rsrc_entry + 4)) {
            (Some(rva), Some(sz)) if rva != 0 && sz != 0 => Some((rva, sz)),
            _ => None,
        }
    } else {
        None
    };

    let sec_table_off = opt_off + opt_size;
    let mut sections = Vec::with_capacity(num_sections.min(64));
    for i in 0..num_sections.min(64) {
        let off = sec_table_off + i * 40;
        if off + 40 > buf.len() {
            break;
        }
        sections.push(SectionHeader {
            virtual_size: read_u32(buf, off + 8)?,
            virtual_address: read_u32(buf, off + 12)?,
            raw_size: read_u32(buf, off + 16)?,
            raw_offset: read_u32(buf, off + 20)?,
        });
    }

    Some(ParsedHeaders {
        subsystem,
        resource_dir,
        sections,
    })
}

fn parse_rsrc(rsrc: &[u8], rsrc_base_rva: u32) -> (bool, VersionStrings) {
    let mut has_icon = false;
    let mut version = VersionStrings::default();

    let Some(entries) = dir_entries(rsrc, 0) else {
        return (false, version);
    };

    for (id, offset_or_data) in entries {
        if id == RT_GROUP_ICON || id == RT_ICON {
            has_icon = true;
        } else if id == RT_VERSION
            && !version.has_any()
            && let Some(payload) = find_first_leaf_data(rsrc, offset_or_data, rsrc_base_rva, 0)
        {
            version = parse_version_strings(payload);
        }
    }

    (has_icon, version)
}

fn dir_entries(rsrc: &[u8], dir_off: usize) -> Option<Vec<(u32, u32)>> {
    let num_named = read_u16(rsrc, dir_off + 12)? as usize;
    let num_id = read_u16(rsrc, dir_off + 14)? as usize;
    let total = num_named.saturating_add(num_id).min(256);
    let mut out = Vec::with_capacity(total);
    for i in 0..total {
        let off = dir_off + 16 + i * 8;
        if off + 8 > rsrc.len() {
            break;
        }
        out.push((read_u32(rsrc, off)?, read_u32(rsrc, off + 4)?));
    }
    Some(out)
}

fn find_first_leaf_data(
    rsrc: &[u8],
    entry_val: u32,
    rsrc_base_rva: u32,
    depth: usize,
) -> Option<&[u8]> {
    if depth > 4 {
        return None;
    }
    if (entry_val & 0x8000_0000) != 0 {
        let sub_off = (entry_val & 0x7FFF_FFFF) as usize;
        for (_, child_val) in dir_entries(rsrc, sub_off)? {
            if let Some(found) = find_first_leaf_data(rsrc, child_val, rsrc_base_rva, depth + 1) {
                return Some(found);
            }
        }
        None
    } else {
        let data_entry_off = entry_val as usize;
        let data_rva = read_u32(rsrc, data_entry_off)?;
        let data_size = read_u32(rsrc, data_entry_off + 4)? as usize;
        let rel = data_rva.checked_sub(rsrc_base_rva)? as usize;
        let end = rel.checked_add(data_size)?;
        rsrc.get(rel..end)
    }
}

fn parse_version_strings(payload: &[u8]) -> VersionStrings {
    VersionStrings {
        product_name: find_utf16_version_value(payload, "ProductName"),
        file_description: find_utf16_version_value(payload, "FileDescription"),
        file_version: find_utf16_version_value(payload, "FileVersion"),
    }
}

/// Finds a UTF-16LE `String` structure entry (`key\0` -> 4-byte align -> `value\0`) in `VS_VERSION_INFO`.
fn find_utf16_version_value(payload: &[u8], key: &str) -> Option<String> {
    let mut needle = Vec::with_capacity((key.len() + 1) * 2);
    for unit in key.encode_utf16() {
        needle.extend_from_slice(&unit.to_le_bytes());
    }
    needle.extend_from_slice(&[0, 0]);

    let pos = payload
        .windows(needle.len())
        .position(|w| w == needle.as_slice())?;
    let val_start = align4(pos + needle.len());
    if val_start >= payload.len() {
        return None;
    }

    let mut units = Vec::new();
    let mut cursor = val_start;
    while cursor + 1 < payload.len() && units.len() < 128 {
        let u = u16::from_le_bytes([payload[cursor], payload[cursor + 1]]);
        if u == 0 {
            break;
        }
        units.push(u);
        cursor += 2;
    }
    let text = String::from_utf16(&units).ok()?;
    let trimmed = text.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn align4(n: usize) -> usize {
    (n + 3) & !3
}

fn read_u16(buf: &[u8], off: usize) -> Option<u16> {
    let bytes: [u8; 2] = buf.get(off..off + 2)?.try_into().ok()?;
    Some(u16::from_le_bytes(bytes))
}

fn read_u32(buf: &[u8], off: usize) -> Option<u32> {
    let bytes: [u8; 4] = buf.get(off..off + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

#[cfg(test)]
pub(crate) mod test_util {
    use super::*;

    /// Builds a minimal valid PE32+ image with optional icon & version resources for offline tests.
    pub fn build_synthetic_pe(
        subsystem: u16,
        with_icon: bool,
        product_name: Option<&str>,
    ) -> Vec<u8> {
        let mut buf = vec![0u8; 0x600];
        // DOS header
        buf[0..2].copy_from_slice(b"MZ");
        buf[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());

        // PE signature + COFF header
        let pe = 0x80;
        buf[pe..pe + 4].copy_from_slice(b"PE\0\0");
        let coff = pe + 4;
        buf[coff + 2..coff + 4].copy_from_slice(&1u16.to_le_bytes()); // 1 section
        let opt_size: u16 = 0xF0;
        buf[coff + 16..coff + 18].copy_from_slice(&opt_size.to_le_bytes());

        // Optional header (PE32+)
        let opt = coff + 20;
        buf[opt..opt + 2].copy_from_slice(&0x20Bu16.to_le_bytes());
        buf[opt + 68..opt + 70].copy_from_slice(&subsystem.to_le_bytes());
        buf[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes()); // NumberOfRvaAndSizes

        let rsrc_rva: u32 = 0x2000;
        let rsrc_raw: u32 = 0x200;
        let rsrc_size: u32 = 0x400;
        if with_icon || product_name.is_some() {
            let dir2 = opt + 112 + 2 * 8;
            buf[dir2..dir2 + 4].copy_from_slice(&rsrc_rva.to_le_bytes());
            buf[dir2 + 4..dir2 + 8].copy_from_slice(&rsrc_size.to_le_bytes());
        }

        // Section table (.rsrc)
        let sec = opt + opt_size as usize;
        buf[sec..sec + 5].copy_from_slice(b".rsrc");
        buf[sec + 8..sec + 12].copy_from_slice(&rsrc_size.to_le_bytes());
        buf[sec + 12..sec + 16].copy_from_slice(&rsrc_rva.to_le_bytes());
        buf[sec + 16..sec + 20].copy_from_slice(&rsrc_size.to_le_bytes());
        buf[sec + 20..sec + 24].copy_from_slice(&rsrc_raw.to_le_bytes());

        // Populate .rsrc root directory
        let r = rsrc_raw as usize;
        let mut root_entries: Vec<(u32, u32)> = Vec::new();
        if with_icon {
            root_entries.push((RT_GROUP_ICON, 0x8000_0060));
        }
        if let Some(name) = product_name {
            // Point directly to a leaf DataEntry at offset 0x80 inside .rsrc
            root_entries.push((RT_VERSION, 0x80));
            let payload_off: usize = 0x100;
            let mut ver_payload = Vec::new();
            // Dummy 6-byte header + UTF-16LE "ProductName\0" + 4-byte align + value\0
            ver_payload.extend_from_slice(&[0u8; 6]);
            for u in "ProductName".encode_utf16() {
                ver_payload.extend_from_slice(&u.to_le_bytes());
            }
            ver_payload.extend_from_slice(&[0, 0]);
            while ver_payload.len() % 4 != 0 {
                ver_payload.push(0);
            }
            for u in name.encode_utf16() {
                ver_payload.extend_from_slice(&u.to_le_bytes());
            }
            ver_payload.extend_from_slice(&[0, 0]);

            let data_rva = rsrc_rva + payload_off as u32;
            let data_sz = ver_payload.len() as u32;
            buf[r + 0x80..r + 0x84].copy_from_slice(&data_rva.to_le_bytes());
            buf[r + 0x84..r + 0x88].copy_from_slice(&data_sz.to_le_bytes());
            buf[r + payload_off..r + payload_off + ver_payload.len()].copy_from_slice(&ver_payload);
        }

        buf[r + 14..r + 16].copy_from_slice(&(root_entries.len() as u16).to_le_bytes());
        for (i, (id, val)) in root_entries.into_iter().enumerate() {
            let e = r + 16 + i * 8;
            buf[e..e + 4].copy_from_slice(&id.to_le_bytes());
            buf[e + 4..e + 8].copy_from_slice(&val.to_le_bytes());
        }

        buf
    }
}

#[cfg(test)]
mod tests {
    use super::test_util::build_synthetic_pe;
    use super::*;

    #[test]
    fn parses_gui_pe_with_icon_and_product_name() {
        let bytes = build_synthetic_pe(2, true, Some("PotPlayer Portable"));
        let meta = inspect_pe_bytes(&bytes).expect("valid PE");
        assert_eq!(meta.subsystem, PeSubsystem::WindowsGui);
        assert!(meta.has_icon_resource);
        assert_eq!(
            meta.version.preferred_display_name(),
            Some("PotPlayer Portable")
        );
    }

    #[test]
    fn parses_cui_pe_without_resources() {
        let bytes = build_synthetic_pe(3, false, None);
        let meta = inspect_pe_bytes(&bytes).expect("valid PE");
        assert_eq!(meta.subsystem, PeSubsystem::WindowsCui);
        assert!(!meta.has_icon_resource);
        assert!(!meta.version.has_any());
    }

    #[test]
    fn rejects_non_pe_and_truncated_buffers() {
        assert!(inspect_pe_bytes(b"not a pe file").is_none());
        assert!(inspect_pe_bytes(b"MZ").is_none());
    }
}
