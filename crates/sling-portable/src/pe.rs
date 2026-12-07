use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

const RT_ICON: u32 = 3;
const RT_GROUP_ICON: u32 = 14;
const RT_VERSION: u32 = 16;

/// Cap header and resource reads so pathological binaries never blow RAM.
const MAX_HEADER_READ_BYTES: usize = 16 * 1024;
const MAX_RSRC_READ_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostArch {
    X86,
    X64,
    Arm64,
}

impl HostArch {
    pub fn current() -> Self {
        #[cfg(target_arch = "aarch64")]
        {
            Self::Arm64
        }
        #[cfg(target_arch = "x86")]
        {
            Self::X86
        }
        #[cfg(not(any(target_arch = "aarch64", target_arch = "x86")))]
        {
            Self::X64
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeArch {
    X86,
    X64,
    Arm64,
    Other(u16),
}

impl PeArch {
    pub fn from_machine(machine: u16) -> Self {
        match machine {
            0x014C => Self::X86,
            0x8664 => Self::X64,
            0xAA64 => Self::Arm64,
            other => Self::Other(other),
        }
    }

    pub fn tag(self) -> Option<&'static str> {
        match self {
            Self::X86 => Some("x86"),
            Self::X64 => Some("x64"),
            Self::Arm64 => Some("arm64"),
            Self::Other(_) => None,
        }
    }

    /// Returns compatibility priority for running this PE on `host`, or `None` if incompatible.
    pub fn compatibility_rank(self, host: HostArch) -> Option<u8> {
        match (host, self) {
            (HostArch::X64, Self::X64) => Some(100),
            (HostArch::X64, Self::X86) => Some(50),
            (HostArch::Arm64, Self::Arm64) => Some(100),
            (HostArch::Arm64, Self::X64) => Some(70),
            (HostArch::Arm64, Self::X86) => Some(40),
            (HostArch::X86, Self::X86) => Some(100),
            _ => None,
        }
    }
}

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
    pub arch: PeArch,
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
    let mut header_buf = vec![0u8; MAX_HEADER_READ_BYTES];
    let n = read_up_to(&mut file, &mut header_buf).ok()?;
    header_buf.truncate(n);

    let parsed = parse_pe_headers(&header_buf)?;
    let (rsrc_rva, rsrc_size) = match parsed.resource_dir {
        Some((rva, size)) if rva != 0 && size != 0 => (rva, size),
        _ => {
            return Some(PeMetadata {
                arch: parsed.arch,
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
            arch: parsed.arch,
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
            arch: parsed.arch,
            subsystem: parsed.subsystem,
            has_icon_resource: false,
            version: VersionStrings::default(),
        });
    }

    if file.seek(SeekFrom::Start(file_offset)).is_err() {
        return Some(PeMetadata {
            arch: parsed.arch,
            subsystem: parsed.subsystem,
            has_icon_resource: false,
            version: VersionStrings::default(),
        });
    }
    let mut rsrc_buf = vec![0u8; to_read];
    let Ok(read_len) = read_up_to(&mut file, &mut rsrc_buf) else {
        return Some(PeMetadata {
            arch: parsed.arch,
            subsystem: parsed.subsystem,
            has_icon_resource: false,
            version: VersionStrings::default(),
        });
    };
    rsrc_buf.truncate(read_len);

    let (has_icon_resource, version) = parse_rsrc(&rsrc_buf, rsrc_rva);
    Some(PeMetadata {
        arch: parsed.arch,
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
            arch: parsed.arch,
            subsystem: parsed.subsystem,
            has_icon_resource: false,
            version: VersionStrings::default(),
        });
    };
    if rsrc_rva == 0 || rsrc_size == 0 {
        return Some(PeMetadata {
            arch: parsed.arch,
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
            arch: parsed.arch,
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
            arch: parsed.arch,
            subsystem: parsed.subsystem,
            has_icon_resource: false,
            version: VersionStrings::default(),
        });
    }
    let (has_icon_resource, version) = parse_rsrc(&data[start..end], rsrc_rva);
    Some(PeMetadata {
        arch: parsed.arch,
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
    arch: PeArch,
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
    let arch = PeArch::from_machine(read_u16(buf, coff_off)?);
    let num_sections = read_u16(buf, coff_off + 2)? as usize;
    let opt_size = read_u16(buf, coff_off + 16)? as usize;
    let opt_off = coff_off + 20;
    let opt_end = opt_off.checked_add(opt_size)?;
    if opt_end > buf.len() || opt_size < 72 {
        return None;
    }

    let magic = read_u16(buf, opt_off)?;
    let (subsystem_raw, data_dir_off, num_rva_off) = match magic {
        0x10B => (
            read_u16(buf, opt_off.checked_add(68)?)?,
            opt_off.checked_add(96)?,
            opt_off.checked_add(92)?,
        ),
        0x20B => (
            read_u16(buf, opt_off.checked_add(68)?)?,
            opt_off.checked_add(112)?,
            opt_off.checked_add(108)?,
        ),
        _ => return None,
    };

    let subsystem = match subsystem_raw {
        2 => PeSubsystem::WindowsGui,
        3 => PeSubsystem::WindowsCui,
        other => PeSubsystem::Other(other),
    };

    let num_rva = if num_rva_off.checked_add(4)? <= opt_end {
        read_u32(buf, num_rva_off).unwrap_or(0)
    } else {
        0
    };
    let resource_dir = if num_rva > 2 {
        let rsrc_entry = data_dir_off.checked_add(2 * 8)?;
        if rsrc_entry.checked_add(8)? <= opt_end {
            match (read_u32(buf, rsrc_entry), read_u32(buf, rsrc_entry + 4)) {
                (Some(rva), Some(sz)) if rva != 0 && sz != 0 => Some((rva, sz)),
                _ => None,
            }
        } else {
            None
        }
    } else {
        None
    };

    let sec_table_off = opt_end;
    let mut sections = Vec::with_capacity(num_sections.min(64));
    for i in 0..num_sections.min(64) {
        let Some(off) = sec_table_off.checked_add(i.checked_mul(40)?) else {
            break;
        };
        if off.checked_add(40).is_none_or(|end| end > buf.len()) {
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
        arch,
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
    let num_named = read_u16(rsrc, dir_off.checked_add(12)?)? as usize;
    let num_id = read_u16(rsrc, dir_off.checked_add(14)?)? as usize;
    let total = num_named.saturating_add(num_id).min(256);
    let base = dir_off.checked_add(16)?;
    let mut out = Vec::with_capacity(total);
    for i in 0..total {
        let Some(off) = base.checked_add(i.checked_mul(8)?) else {
            break;
        };
        if off.checked_add(8).is_none_or(|end| end > rsrc.len()) {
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
        let data_size = read_u32(rsrc, data_entry_off.checked_add(4)?)? as usize;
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

/// Finds a UTF-16LE `String` structure entry (`[wLength, wValueLength, wType=1] + key\0` ->
/// 4-byte align -> `value\0`) in `VS_VERSION_INFO`, validating `wValueLength` so empty
/// version fields never bleed into the next key header.
fn find_utf16_version_value(payload: &[u8], key: &str) -> Option<String> {
    let mut needle = Vec::with_capacity((key.len() + 1) * 2);
    for unit in key.encode_utf16() {
        needle.extend_from_slice(&unit.to_le_bytes());
    }
    needle.extend_from_slice(&[0, 0]);

    let mut search_from = 0usize;
    while search_from + needle.len() <= payload.len() {
        let rel_pos = payload[search_from..]
            .windows(needle.len())
            .position(|w| w == needle.as_slice())?;
        let pos = search_from + rel_pos;
        search_from = pos + 2;

        if pos < 6 {
            continue;
        }
        let header_off = pos - 6;
        let w_length = read_u16(payload, header_off)? as usize;
        let w_value_len = read_u16(payload, header_off + 2)? as usize;
        let w_type = read_u16(payload, header_off + 4)?;

        // Text String entries must have wType == 1 and non-empty wValueLength.
        if w_type != 1 || w_value_len == 0 {
            continue;
        }

        let val_start = align4(pos.checked_add(needle.len())?);
        let struct_end = header_off.saturating_add(w_length).min(payload.len());
        let limit_end = if w_length >= 6 {
            struct_end
        } else {
            payload.len()
        };
        if val_start >= limit_end {
            continue;
        }

        let max_units = w_value_len.min(128);
        let mut units = Vec::with_capacity(max_units);
        let mut cursor = val_start;
        while cursor + 1 < limit_end && units.len() < max_units {
            let u = u16::from_le_bytes([payload[cursor], payload[cursor + 1]]);
            if u == 0 {
                break;
            }
            units.push(u);
            cursor += 2;
        }
        if let Ok(text) = String::from_utf16(&units) {
            let trimmed = text.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn align4(n: usize) -> usize {
    (n.saturating_add(3)) & !3
}

fn read_u16(buf: &[u8], off: usize) -> Option<u16> {
    let end = off.checked_add(2)?;
    let bytes: [u8; 2] = buf.get(off..end)?.try_into().ok()?;
    Some(u16::from_le_bytes(bytes))
}

fn read_u32(buf: &[u8], off: usize) -> Option<u32> {
    let end = off.checked_add(4)?;
    let bytes: [u8; 4] = buf.get(off..end)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

#[cfg(test)]
pub(crate) mod test_util {
    use super::*;

    /// Builds a minimal valid x64 PE32+ image with optional icon & version resources for offline tests.
    pub fn build_synthetic_pe(
        subsystem: u16,
        with_icon: bool,
        product_name: Option<&str>,
    ) -> Vec<u8> {
        build_synthetic_pe_with_arch(0x8664, subsystem, with_icon, product_name)
    }

    /// Builds a minimal valid PE image with an explicit COFF `Machine` (`0x014C` x86, `0x8664` x64, `0xAA64` ARM64).
    pub fn build_synthetic_pe_with_arch(
        machine: u16,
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
        buf[coff..coff + 2].copy_from_slice(&machine.to_le_bytes());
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
            append_version_string(&mut ver_payload, "ProductName", name);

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

    pub fn append_version_string(out: &mut Vec<u8>, key: &str, value: &str) {
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
        let start = out.len();
        out.extend_from_slice(&[0u8; 6]); // placeholder for wLength, wValueLength, wType
        for u in key.encode_utf16() {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&[0, 0]);
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
        let val_units = if value.is_empty() {
            0u16
        } else {
            let mut count = 0u16;
            for u in value.encode_utf16() {
                out.extend_from_slice(&u.to_le_bytes());
                count += 1;
            }
            out.extend_from_slice(&[0, 0]);
            count + 1
        };
        let total_len = (out.len() - start) as u16;
        out[start..start + 2].copy_from_slice(&total_len.to_le_bytes());
        out[start + 2..start + 4].copy_from_slice(&val_units.to_le_bytes());
        out[start + 4..start + 6].copy_from_slice(&1u16.to_le_bytes());
    }
}

#[cfg(test)]
mod tests {
    use super::test_util::{append_version_string, build_synthetic_pe};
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

    #[test]
    fn empty_product_name_does_not_bleed_into_next_version_key() {
        let mut payload = Vec::new();
        append_version_string(&mut payload, "ProductName", "");
        append_version_string(&mut payload, "FileDescription", "Clean Utility");
        let parsed = parse_version_strings(&payload);
        assert_eq!(parsed.product_name, None);
        assert_eq!(parsed.file_description.as_deref(), Some("Clean Utility"));
        assert_eq!(parsed.preferred_display_name(), Some("Clean Utility"));
    }

    #[test]
    fn truncated_optional_header_does_not_read_section_table_as_data_dir() {
        let mut bytes = build_synthetic_pe(2, true, Some("ShouldNotRead"));
        // Shrink OptionalHeader size to 72 bytes (smaller than DataDirectory offset 112)
        let coff = 0x84;
        bytes[coff + 16..coff + 18].copy_from_slice(&72u16.to_le_bytes());
        let meta = inspect_pe_bytes(&bytes).expect("valid minimal optional header");
        assert_eq!(meta.subsystem, PeSubsystem::WindowsGui);
        assert!(!meta.has_icon_resource);
        assert_eq!(meta.version.product_name, None);
    }
}
