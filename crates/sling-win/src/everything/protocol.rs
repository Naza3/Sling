use std::path::PathBuf;

use sling_core::{FileSearchItem, is_safe_local_file_path};

pub(super) const EVERYTHING_IPC_COPYDATAQUERYW: usize = 2;
pub(super) const EVERYTHING_IPC_COPYDATA_QUERY2W: usize = 18;

const MAX_NUL_UTF16_UNITS: usize = 32_768;

const EVERYTHING_IPC_FOLDER: u32 = 0x0000_0001;
const EVERYTHING_IPC_DRIVE: u32 = 0x0000_0002;
const EVERYTHING_IPC_SORT_NAME_ASCENDING: u32 = 1;

const EVERYTHING_IPC_QUERY2_REQUEST_NAME: u32 = 0x0000_0001;
const EVERYTHING_IPC_QUERY2_REQUEST_PATH: u32 = 0x0000_0002;
const EVERYTHING_IPC_QUERY2_REQUEST_FULL_PATH_AND_NAME: u32 = 0x0000_0004;
const EVERYTHING_IPC_QUERY2_REQUEST_EXTENSION: u32 = 0x0000_0008;
const EVERYTHING_IPC_QUERY2_REQUEST_SIZE: u32 = 0x0000_0010;

/// Encodes an `EVERYTHING_IPC_QUERY2` UTF-16LE packet (`#pragma pack(1)`).
pub(crate) fn encode_query2_packet(
    reply_hwnd: u32,
    reply_msg_id: u32,
    query: &str,
    max_results: u32,
) -> Vec<u8> {
    let request_flags = EVERYTHING_IPC_QUERY2_REQUEST_NAME
        | EVERYTHING_IPC_QUERY2_REQUEST_PATH
        | EVERYTHING_IPC_QUERY2_REQUEST_SIZE;
    let utf16: Vec<u16> = query.encode_utf16().chain(std::iter::once(0)).collect();
    let mut out = Vec::with_capacity(28 + utf16.len() * 2);
    for field in [
        reply_hwnd,
        reply_msg_id,
        0,
        0,
        max_results,
        request_flags,
        EVERYTHING_IPC_SORT_NAME_ASCENDING,
    ] {
        out.extend_from_slice(&field.to_le_bytes());
    }
    for unit in utf16 {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

/// Encodes an `EVERYTHING_IPC_QUERYW` (IPC v1) UTF-16LE packet (`#pragma pack(1)`).
pub(crate) fn encode_query1_packet(
    reply_hwnd: u32,
    reply_msg_id: u32,
    query: &str,
    max_results: u32,
) -> Vec<u8> {
    let utf16: Vec<u16> = query.encode_utf16().chain(std::iter::once(0)).collect();
    let mut out = Vec::with_capacity(20 + utf16.len() * 2);
    for field in [reply_hwnd, reply_msg_id, 0, 0, max_results] {
        out.extend_from_slice(&field.to_le_bytes());
    }
    for unit in utf16 {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

/// Safely decodes an `EVERYTHING_IPC_LIST2` response buffer with full bounds and item-count caps.
pub(crate) fn decode_list2_packet(
    buf: &[u8],
    max_results: usize,
) -> Option<(u32, Vec<FileSearchItem>)> {
    if buf.len() < 20 {
        return None;
    }
    let totitems = read_u32(buf, 0)?;
    let numitems = read_u32(buf, 4)? as usize;
    let request_flags = read_u32(buf, 12)?;
    let items_end = 20usize.checked_add(numitems.checked_mul(8)?)?;
    if items_end > buf.len() {
        return None;
    }

    let capped = numitems.min(max_results.max(1));
    let mut out = Vec::with_capacity(capped.min(64));
    for i in 0..capped {
        let base = 20 + i * 8;
        let flags = read_u32(buf, base)?;
        let mut cursor = read_u32(buf, base + 4)? as usize;
        if cursor > buf.len() {
            continue;
        }

        let mut name = String::new();
        let mut dir_path = String::new();
        let mut full_path = String::new();
        let mut size_bytes: Option<u64> = None;

        if (request_flags & EVERYTHING_IPC_QUERY2_REQUEST_NAME) != 0 {
            let Some((s, next)) = read_len_prefixed_utf16(buf, cursor) else {
                continue;
            };
            name = s;
            cursor = next;
        }
        if (request_flags & EVERYTHING_IPC_QUERY2_REQUEST_PATH) != 0 {
            let Some((s, next)) = read_len_prefixed_utf16(buf, cursor) else {
                continue;
            };
            dir_path = s;
            cursor = next;
        }
        if (request_flags & EVERYTHING_IPC_QUERY2_REQUEST_FULL_PATH_AND_NAME) != 0 {
            let Some((s, next)) = read_len_prefixed_utf16(buf, cursor) else {
                continue;
            };
            full_path = s;
            cursor = next;
        }
        if (request_flags & EVERYTHING_IPC_QUERY2_REQUEST_EXTENSION) != 0 {
            let Some((_, next)) = read_len_prefixed_utf16(buf, cursor) else {
                continue;
            };
            cursor = next;
        }
        if (request_flags & EVERYTHING_IPC_QUERY2_REQUEST_SIZE) != 0 {
            let Some(raw_size) = read_u64(buf, cursor) else {
                continue;
            };
            if raw_size != u64::MAX {
                size_bytes = Some(raw_size);
            }
        }

        let is_folder = (flags & (EVERYTHING_IPC_FOLDER | EVERYTHING_IPC_DRIVE)) != 0;
        let joined = if !full_path.is_empty() {
            PathBuf::from(&full_path)
        } else {
            join_windows_path(&dir_path, &name)
        };
        let display_name = if !name.is_empty() {
            name
        } else {
            joined
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| joined.display().to_string())
        };
        if is_safe_local_file_path(&joined) {
            out.push(FileSearchItem {
                name: display_name,
                path: joined,
                is_folder,
                size_bytes: if is_folder { None } else { size_bytes },
            });
        }
    }

    Some((totitems, out))
}

/// Safely decodes an `EVERYTHING_IPC_LISTW` (IPC v1) response buffer with full bounds and item caps.
pub(crate) fn decode_list1_packet(
    buf: &[u8],
    max_results: usize,
) -> Option<(u32, Vec<FileSearchItem>)> {
    if buf.len() < 28 {
        return None;
    }
    let totitems = read_u32(buf, 8)?;
    let numitems = read_u32(buf, 20)? as usize;
    let items_end = 28usize.checked_add(numitems.checked_mul(12)?)?;
    if items_end > buf.len() {
        return None;
    }

    let capped = numitems.min(max_results.max(1));
    let mut out = Vec::with_capacity(capped.min(64));
    for i in 0..capped {
        let base = 28 + i * 12;
        let flags = read_u32(buf, base)?;
        let name_off = read_u32(buf, base + 4)? as usize;
        let path_off = read_u32(buf, base + 8)? as usize;
        let Some(name) = read_nul_utf16(buf, name_off) else {
            continue;
        };
        let dir_path = read_nul_utf16(buf, path_off).unwrap_or_default();
        let is_folder = (flags & (EVERYTHING_IPC_FOLDER | EVERYTHING_IPC_DRIVE)) != 0;
        let path = join_windows_path(&dir_path, &name);
        if is_safe_local_file_path(&path) {
            out.push(FileSearchItem {
                name,
                path,
                is_folder,
                size_bytes: None,
            });
        }
    }

    Some((totitems, out))
}

fn join_windows_path(dir: &str, name: &str) -> PathBuf {
    if dir.is_empty() {
        return PathBuf::from(name);
    }
    if name.is_empty() {
        return PathBuf::from(dir);
    }
    if dir.ends_with('\\') || dir.ends_with('/') {
        PathBuf::from(format!("{dir}{name}"))
    } else {
        PathBuf::from(format!("{dir}\\{name}"))
    }
}

fn read_u32(buf: &[u8], offset: usize) -> Option<u32> {
    let slice: [u8; 4] = buf.get(offset..offset.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_le_bytes(slice))
}

fn read_u64(buf: &[u8], offset: usize) -> Option<u64> {
    let slice: [u8; 8] = buf.get(offset..offset.checked_add(8)?)?.try_into().ok()?;
    Some(u64::from_le_bytes(slice))
}

fn read_len_prefixed_utf16(buf: &[u8], offset: usize) -> Option<(String, usize)> {
    let char_len = read_u32(buf, offset)? as usize;
    let str_start = offset.checked_add(4)?;
    let byte_len = char_len.checked_mul(2)?;
    let str_end = str_start.checked_add(byte_len)?;
    let nul_end = str_end.checked_add(2)?;
    if nul_end > buf.len() {
        return None;
    }
    let units: Vec<u16> = buf[str_start..str_end]
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[lo, hi]| u16::from_le_bytes([lo, hi]))
        .collect();
    Some((String::from_utf16_lossy(&units), nul_end))
}

fn read_nul_utf16(buf: &[u8], offset: usize) -> Option<String> {
    if offset >= buf.len() {
        return None;
    }
    let mut units = Vec::new();
    let mut pos = offset;
    while pos + 1 < buf.len() {
        let u = u16::from_le_bytes([buf[pos], buf[pos + 1]]);
        if u == 0 {
            return Some(String::from_utf16_lossy(&units));
        }
        if units.len() >= MAX_NUL_UTF16_UNITS {
            return None;
        }
        units.push(u);
        pos += 2;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn push_len_utf16(out: &mut Vec<u8>, s: &str) {
        let units: Vec<u16> = s.encode_utf16().collect();
        out.extend_from_slice(&(units.len() as u32).to_le_bytes());
        for u in units {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }

    fn push_nul_utf16(out: &mut Vec<u8>, s: &str) {
        for u in s.encode_utf16() {
            out.extend_from_slice(&u.to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
    }

    #[test]
    fn encodes_query2_and_decodes_list2_files_folders_and_cjk_names() {
        let pkt = encode_query2_packet(0x1234, 99, "项目文档.pdf", 12);
        assert_eq!(read_u32(&pkt, 0), Some(0x1234));
        assert_eq!(read_u32(&pkt, 4), Some(99));
        assert_eq!(read_u32(&pkt, 16), Some(12));
        assert_eq!(read_nul_utf16(&pkt, 28).as_deref(), Some("项目文档.pdf"));

        let req_flags = EVERYTHING_IPC_QUERY2_REQUEST_NAME
            | EVERYTHING_IPC_QUERY2_REQUEST_PATH
            | EVERYTHING_IPC_QUERY2_REQUEST_SIZE;
        let mut data = Vec::new();
        let data_base = 20 + 2 * 8;

        let item0_off = data_base + data.len();
        push_len_utf16(&mut data, "简历.pdf");
        push_len_utf16(&mut data, r"D:\Docs");
        data.extend_from_slice(&42_500u64.to_le_bytes());

        let item1_off = data_base + data.len();
        push_len_utf16(&mut data, "Sling");
        push_len_utf16(&mut data, r"D:\");
        data.extend_from_slice(&u64::MAX.to_le_bytes());

        let mut list = Vec::new();
        for f in [
            148u32,
            2,
            0,
            req_flags,
            EVERYTHING_IPC_SORT_NAME_ASCENDING,
            0,
            item0_off as u32,
            EVERYTHING_IPC_FOLDER,
            item1_off as u32,
        ] {
            list.extend_from_slice(&f.to_le_bytes());
        }
        list.extend_from_slice(&data);

        let (total, items) = decode_list2_packet(&list, 12).expect("valid v2 list");
        assert_eq!(total, 148);
        assert_eq!(items.len(), 2);
        assert_eq!(decode_list2_packet(&list, 1).unwrap().1.len(), 1);
        assert_eq!(items[0].name, "简历.pdf");
        assert_eq!(items[0].path, PathBuf::from(r"D:\Docs\简历.pdf"));
        assert!(!items[0].is_folder);
        assert_eq!(items[0].size_bytes, Some(42_500));

        assert_eq!(items[1].name, "Sling");
        assert_eq!(items[1].path, PathBuf::from(r"D:\Sling"));
        assert!(items[1].is_folder);
        assert_eq!(items[1].size_bytes, None);
    }

    #[test]
    fn decodes_list1_fallback_and_rejects_truncated_buffers() {
        let mut data = Vec::new();
        let data_base = 28 + 12;
        let name_off = data_base + data.len();
        push_nul_utf16(&mut data, "Cargo.toml");
        let path_off = data_base + data.len();
        push_nul_utf16(&mut data, r"D:\Programming\Sling");

        let mut list = Vec::new();
        for val in [0u32, 1, 1, 0, 1, 1, 0, 0, name_off as u32, path_off as u32] {
            list.extend_from_slice(&val.to_le_bytes());
        }
        list.extend_from_slice(&data);

        let (total, items) = decode_list1_packet(&list, 12).expect("valid v1 list");
        assert_eq!(total, 1);
        assert_eq!(items.len(), 1);
        assert_eq!(
            items[0].path,
            PathBuf::from(r"D:\Programming\Sling\Cargo.toml")
        );

        assert!(decode_list2_packet(&[0u8; 8], 12).is_none());
        assert!(decode_list1_packet(&[0u8; 8], 12).is_none());
    }
}
