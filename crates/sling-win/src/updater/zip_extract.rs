use sling_core::{SlingError, SlingResult};

/// Maximum permitted uncompressed `sling.exe` size (64 MiB zip-bomb ceiling).
pub const MAX_STAGED_EXE_BYTES: usize = 64 * 1024 * 1024;

const EOCD_SIG: u32 = 0x0605_4b50;
const CD_HEADER_SIG: u32 = 0x0201_4b50;
const LOCAL_HEADER_SIG: u32 = 0x0403_4b50;
const METHOD_STORED: u16 = 0;
const METHOD_DEFLATE: u16 = 8;

/// Validates that `bytes` is a structurally sound Windows PE executable matching the host CPU
/// architecture (`MZ` DOS header -> bounded `e_lfanew` -> `PE\0\0` signature -> host COFF machine).
pub(crate) fn is_valid_host_pe(bytes: &[u8]) -> bool {
    if bytes.len() < 64 || &bytes[..2] != b"MZ" {
        return false;
    }
    let Some(pe_off_bytes) = bytes.get(60..64).and_then(|s| <[u8; 4]>::try_from(s).ok()) else {
        return false;
    };
    let pe_offset = u32::from_le_bytes(pe_off_bytes) as usize;
    let Some(pe_end) = pe_offset.checked_add(24) else {
        return false;
    };
    if pe_offset < 64 || pe_end > bytes.len() {
        return false;
    }
    if &bytes[pe_offset..pe_offset + 4] != b"PE\0\0" {
        return false;
    }
    let machine = u16::from_le_bytes([bytes[pe_offset + 4], bytes[pe_offset + 5]]);
    let expected_machine: u16 = if cfg!(target_arch = "aarch64") {
        0xAA64
    } else if cfg!(target_arch = "x86") {
        0x014C
    } else {
        0x8664
    };
    machine == expected_machine
}

/// Extracts ONLY the top-level `sling.exe` binary from a verified Sling release ZIP archive.
/// Enforces single-disk EOCD, exact top-level filename (no duplicates/traversal), exact declared
/// uncompressed size ceiling (prevents deflate bombs), CRC-32 integrity, and host-architecture PE header.
pub fn extract_sling_exe_from_zip(zip_bytes: &[u8]) -> SlingResult<Vec<u8>> {
    let eocd_pos = find_eocd(zip_bytes)?;
    let disk_num = read_u16(zip_bytes, eocd_pos + 4)?;
    let cd_disk = read_u16(zip_bytes, eocd_pos + 6)?;
    let entries_on_disk = read_u16(zip_bytes, eocd_pos + 8)?;
    let total_entries = read_u16(zip_bytes, eocd_pos + 10)?;
    let cd_size = read_u32(zip_bytes, eocd_pos + 12)? as usize;
    let cd_offset = read_u32(zip_bytes, eocd_pos + 16)? as usize;

    if disk_num != 0 || cd_disk != 0 || entries_on_disk != total_entries {
        return Err(SlingError::Platform(
            "multi-disk ZIP release archives are not supported".into(),
        ));
    }
    if total_entries == u16::MAX || cd_size == u32::MAX as usize || cd_offset == u32::MAX as usize {
        return Err(SlingError::Platform(
            "ZIP64 release archives are not supported".into(),
        ));
    }
    let cd_end = cd_offset
        .checked_add(cd_size)
        .filter(|&end| end <= eocd_pos)
        .ok_or_else(|| SlingError::Platform("corrupt ZIP central directory bounds".into()))?;

    let mut cursor = cd_offset;
    let mut matched_entry: Option<CentralEntry> = None;

    for _ in 0..total_entries {
        if cursor.saturating_add(46) > cd_end {
            return Err(SlingError::Platform(
                "truncated ZIP central directory entry".into(),
            ));
        }
        if read_u32(zip_bytes, cursor)? != CD_HEADER_SIG {
            return Err(SlingError::Platform(
                "invalid ZIP central directory signature".into(),
            ));
        }
        let flags = read_u16(zip_bytes, cursor + 8)?;
        let method = read_u16(zip_bytes, cursor + 10)?;
        let crc32 = read_u32(zip_bytes, cursor + 16)?;
        let comp_size = read_u32(zip_bytes, cursor + 20)? as usize;
        let uncomp_size = read_u32(zip_bytes, cursor + 24)? as usize;
        let name_len = read_u16(zip_bytes, cursor + 28)? as usize;
        let extra_len = read_u16(zip_bytes, cursor + 30)? as usize;
        let comment_len = read_u16(zip_bytes, cursor + 32)? as usize;
        let local_offset = read_u32(zip_bytes, cursor + 42)? as usize;

        let name_start = cursor + 46;
        let name_end = name_start
            .checked_add(name_len)
            .filter(|&end| end <= cd_end)
            .ok_or_else(|| SlingError::Platform("corrupt ZIP entry name bounds".into()))?;
        let next_cursor = name_end
            .checked_add(extra_len)
            .and_then(|v| v.checked_add(comment_len))
            .filter(|&end| end <= cd_end)
            .ok_or_else(|| SlingError::Platform("corrupt ZIP entry metadata bounds".into()))?;

        if let Ok(name) = std::str::from_utf8(&zip_bytes[name_start..name_end])
            && name.eq_ignore_ascii_case("sling.exe")
        {
            if matched_entry.is_some() {
                return Err(SlingError::Platform(
                    "ZIP archive contains duplicate sling.exe entries".into(),
                ));
            }
            matched_entry = Some(CentralEntry {
                flags,
                method,
                crc32,
                comp_size,
                uncomp_size,
                local_offset,
            });
        }
        cursor = next_cursor;
    }

    if cursor != cd_end {
        return Err(SlingError::Platform(
            "ZIP central directory trailing bytes mismatch".into(),
        ));
    }

    let entry = matched_entry
        .ok_or_else(|| SlingError::Platform("ZIP archive does not contain sling.exe".into()))?;

    if (entry.flags & 0x0001) != 0 {
        return Err(SlingError::Platform(
            "encrypted ZIP entries are not supported".into(),
        ));
    }
    if entry.uncomp_size == 0 || entry.uncomp_size > MAX_STAGED_EXE_BYTES {
        return Err(SlingError::Platform(
            "sling.exe size outside allowed bounds".into(),
        ));
    }
    if entry.comp_size > MAX_STAGED_EXE_BYTES {
        return Err(SlingError::Platform(
            "compressed sling.exe exceeds size ceiling".into(),
        ));
    }

    let lo = entry.local_offset;
    if lo.saturating_add(30) > cd_offset || read_u32(zip_bytes, lo)? != LOCAL_HEADER_SIG {
        return Err(SlingError::Platform(
            "invalid ZIP local file header for sling.exe".into(),
        ));
    }
    let local_flags = read_u16(zip_bytes, lo + 6)?;
    let local_method = read_u16(zip_bytes, lo + 8)?;
    if (local_flags & 0x0001) != 0 || local_method != entry.method {
        return Err(SlingError::Platform(
            "ZIP local file header flags or compression method mismatch".into(),
        ));
    }
    let local_name_len = read_u16(zip_bytes, lo + 26)? as usize;
    let local_extra_len = read_u16(zip_bytes, lo + 28)? as usize;
    let local_name_start = lo + 30;
    let local_name_end = local_name_start
        .checked_add(local_name_len)
        .filter(|&end| end <= cd_offset)
        .ok_or_else(|| SlingError::Platform("corrupt ZIP local filename bounds".into()))?;
    let local_name = std::str::from_utf8(&zip_bytes[local_name_start..local_name_end])
        .map_err(|_| SlingError::Platform("non-UTF-8 local filename".into()))?;
    if !local_name.eq_ignore_ascii_case("sling.exe") {
        return Err(SlingError::Platform(
            "ZIP local header filename mismatch for sling.exe".into(),
        ));
    }

    let data_start = local_name_end
        .checked_add(local_extra_len)
        .filter(|&s| s <= cd_offset)
        .ok_or_else(|| SlingError::Platform("corrupt ZIP local data offset".into()))?;
    let data_end = data_start
        .checked_add(entry.comp_size)
        .filter(|&e| e <= cd_offset)
        .ok_or_else(|| SlingError::Platform("truncated ZIP entry payload".into()))?;
    let payload = &zip_bytes[data_start..data_end];

    let exe_bytes = match entry.method {
        METHOD_STORED => {
            if entry.comp_size != entry.uncomp_size {
                return Err(SlingError::Platform(
                    "stored ZIP entry compressed/uncompressed length mismatch".into(),
                ));
            }
            payload.to_vec()
        }
        METHOD_DEFLATE => {
            // Cap inflation strictly at `entry.uncomp_size` (already <= MAX_STAGED_EXE_BYTES)
            // so a forged tiny header cannot allocate 64 MiB during decompression.
            miniz_oxide::inflate::decompress_to_vec_with_limit(payload, entry.uncomp_size)
                .map_err(|err| SlingError::Platform(format!("ZIP deflate failed: {err:?}")))?
        }
        other => {
            return Err(SlingError::Platform(format!(
                "unsupported ZIP compression method: {other}"
            )));
        }
    };

    if exe_bytes.len() != entry.uncomp_size {
        return Err(SlingError::Platform(
            "decompressed sling.exe length mismatch".into(),
        ));
    }
    if crc32fast::hash(&exe_bytes) != entry.crc32 {
        return Err(SlingError::Platform(
            "sling.exe CRC-32 integrity check failed".into(),
        ));
    }
    if !is_valid_host_pe(&exe_bytes) {
        return Err(SlingError::Platform(
            "extracted sling.exe is not a valid host-architecture Windows PE executable".into(),
        ));
    }

    Ok(exe_bytes)
}

struct CentralEntry {
    flags: u16,
    method: u16,
    crc32: u32,
    comp_size: usize,
    uncomp_size: usize,
    local_offset: usize,
}

fn find_eocd(data: &[u8]) -> SlingResult<usize> {
    if data.len() < 22 {
        return Err(SlingError::Platform("ZIP archive too small".into()));
    }
    let min_pos = data.len().saturating_sub(22 + 65_535);
    let mut pos = data.len() - 22;
    loop {
        if read_u32(data, pos)? == EOCD_SIG {
            let comment_len = read_u16(data, pos + 20)? as usize;
            if pos + 22 + comment_len == data.len() {
                return Ok(pos);
            }
        }
        if pos == min_pos {
            break;
        }
        pos -= 1;
    }
    Err(SlingError::Platform(
        "ZIP end-of-central-directory record not found".into(),
    ))
}

fn read_u16(data: &[u8], offset: usize) -> SlingResult<u16> {
    let end = offset
        .checked_add(2)
        .ok_or_else(|| SlingError::Platform("ZIP u16 offset overflow".into()))?;
    let bytes: [u8; 2] = data
        .get(offset..end)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| SlingError::Platform("unexpected EOF reading ZIP u16".into()))?;
    Ok(u16::from_le_bytes(bytes))
}

fn read_u32(data: &[u8], offset: usize) -> SlingResult<u32> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| SlingError::Platform("ZIP u32 offset overflow".into()))?;
    let bytes: [u8; 4] = data
        .get(offset..end)
        .and_then(|s| s.try_into().ok())
        .ok_or_else(|| SlingError::Platform("unexpected EOF reading ZIP u32".into()))?;
    Ok(u32::from_le_bytes(bytes))
}

#[cfg(test)]
pub(crate) fn make_valid_host_pe_bytes(extra_tag: u8) -> Vec<u8> {
    let mut pe = vec![extra_tag; 128];
    pe[0] = b'M';
    pe[1] = b'Z';
    pe[60..64].copy_from_slice(&64u32.to_le_bytes());
    pe[64..68].copy_from_slice(b"PE\0\0");
    let machine: u16 = if cfg!(target_arch = "aarch64") {
        0xAA64
    } else if cfg!(target_arch = "x86") {
        0x014C
    } else {
        0x8664
    };
    pe[68..70].copy_from_slice(&machine.to_le_bytes());
    pe
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestZipEntry<'a> = (&'a str, &'a [u8], u16, u16, Option<usize>);

    fn build_test_zip(entries: &[TestZipEntry<'_>]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for &(name, raw, method, flags, fake_uncomp) in entries {
            let local_offset = out.len() as u32;
            let crc = crc32fast::hash(raw);
            let comp = match method {
                METHOD_STORED => raw.to_vec(),
                METHOD_DEFLATE => miniz_oxide::deflate::compress_to_vec(raw, 6),
                _ => unreachable!(),
            };
            let uncomp_declared = fake_uncomp.unwrap_or(raw.len()) as u32;
            let local_crc = if (flags & 0x0008) != 0 { 0 } else { crc };
            let local_comp = if (flags & 0x0008) != 0 {
                0
            } else {
                comp.len() as u32
            };
            let local_uncomp = if (flags & 0x0008) != 0 {
                0
            } else {
                uncomp_declared
            };
            let name_bytes = name.as_bytes();

            // Local file header
            out.extend_from_slice(&LOCAL_HEADER_SIG.to_le_bytes());
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&flags.to_le_bytes());
            out.extend_from_slice(&method.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&local_crc.to_le_bytes());
            out.extend_from_slice(&local_comp.to_le_bytes());
            out.extend_from_slice(&local_uncomp.to_le_bytes());
            out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_bytes);
            out.extend_from_slice(&comp);
            if (flags & 0x0008) != 0 {
                // Optional trailing data descriptor (matching PowerShell Compress-Archive).
                out.extend_from_slice(&crc.to_le_bytes());
                out.extend_from_slice(&(comp.len() as u32).to_le_bytes());
                out.extend_from_slice(&uncomp_declared.to_le_bytes());
            }

            // Central directory entry
            cd.extend_from_slice(&CD_HEADER_SIG.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&flags.to_le_bytes());
            cd.extend_from_slice(&method.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&crc.to_le_bytes());
            cd.extend_from_slice(&(comp.len() as u32).to_le_bytes());
            cd.extend_from_slice(&uncomp_declared.to_le_bytes());
            cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&local_offset.to_le_bytes());
            cd.extend_from_slice(name_bytes);
        }

        let cd_offset = out.len() as u32;
        let cd_size = cd.len() as u32;
        out.extend_from_slice(&cd);

        // EOCD
        out.extend_from_slice(&EOCD_SIG.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn extracts_stored_deflated_and_data_descriptor_zips_and_rejects_adversarial_archives() {
        let valid_pe = make_valid_host_pe_bytes(0x42);

        // 1. Standard Deflate + sibling files
        let deflated_zip = build_test_zip(&[
            ("README.md", b"# Sling", METHOD_DEFLATE, 0, None),
            ("sling.exe", &valid_pe, METHOD_DEFLATE, 0, None),
            ("portable", b"", METHOD_STORED, 0, None),
        ]);
        assert_eq!(extract_sling_exe_from_zip(&deflated_zip).unwrap(), valid_pe);

        // 2. Data descriptor bit 3 (0x0008, matching PowerShell Compress-Archive)
        let dd_zip = build_test_zip(&[("sling.exe", &valid_pe, METHOD_DEFLATE, 0x0008, None)]);
        assert_eq!(extract_sling_exe_from_zip(&dd_zip).unwrap(), valid_pe);

        // 3. Case-insensitive top-level Stored
        let stored_zip = build_test_zip(&[("SLING.EXE", &valid_pe, METHOD_STORED, 0, None)]);
        assert_eq!(extract_sling_exe_from_zip(&stored_zip).unwrap(), valid_pe);

        // 4. Rejects traversal, nested, duplicate, encrypted, fake-small uncomp bomb, wrong-arch PE, bad CRC
        assert!(
            extract_sling_exe_from_zip(&build_test_zip(&[(
                "../sling.exe",
                &valid_pe,
                METHOD_STORED,
                0,
                None
            )]))
            .is_err()
        );
        assert!(
            extract_sling_exe_from_zip(&build_test_zip(&[(
                "sub/sling.exe",
                &valid_pe,
                METHOD_STORED,
                0,
                None
            )]))
            .is_err()
        );
        assert!(
            extract_sling_exe_from_zip(&build_test_zip(&[
                ("sling.exe", &valid_pe, METHOD_STORED, 0, None),
                ("SLING.EXE", &valid_pe, METHOD_STORED, 0, None),
            ]))
            .is_err()
        );
        assert!(
            extract_sling_exe_from_zip(&build_test_zip(&[(
                "sling.exe",
                &valid_pe,
                METHOD_DEFLATE,
                0x0001,
                None
            )]))
            .is_err()
        );
        assert!(
            extract_sling_exe_from_zip(&build_test_zip(&[(
                "sling.exe",
                &valid_pe,
                METHOD_DEFLATE,
                0,
                Some(32)
            )]))
            .is_err()
        );

        let mut wrong_arch_pe = valid_pe.clone();
        wrong_arch_pe[68..70].copy_from_slice(&0x014Cu16.to_le_bytes()); // x86 on x64 host
        if !cfg!(target_arch = "x86") {
            assert!(
                extract_sling_exe_from_zip(&build_test_zip(&[(
                    "sling.exe",
                    &wrong_arch_pe,
                    METHOD_STORED,
                    0,
                    None
                )]))
                .is_err()
            );
        }

        let mut bad_crc = stored_zip;
        bad_crc[30 + 9] ^= 0xFF;
        assert!(extract_sling_exe_from_zip(&bad_crc).is_err());
    }
}
