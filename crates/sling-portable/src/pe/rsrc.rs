use super::{VersionStrings, read_u16, read_u32};

pub(super) const RT_ICON: u32 = 3;
pub(super) const RT_GROUP_ICON: u32 = 14;
pub(super) const RT_VERSION: u32 = 16;

pub(super) fn parse_rsrc(rsrc: &[u8], rsrc_base_rva: u32) -> (bool, VersionStrings) {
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

pub(super) fn parse_version_strings(payload: &[u8]) -> VersionStrings {
    VersionStrings {
        product_name: find_utf16_version_value(payload, "ProductName"),
        file_description: find_utf16_version_value(payload, "FileDescription"),
        file_version: find_utf16_version_value(payload, "FileVersion"),
        company_name: find_utf16_version_value(payload, "CompanyName"),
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
