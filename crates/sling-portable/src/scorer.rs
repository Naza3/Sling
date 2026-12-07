use sling_core::ScoreBreakdown;

use crate::pe::{PeMetadata, PeSubsystem};

pub const PASS_THRESHOLD: i32 = 50;
pub const SECONDARY_SUITE_THRESHOLD: i32 = 75;

#[derive(Clone, Debug)]
pub struct ScoringInput<'a> {
    pub file_stem: &'a str,
    pub parent_folder: Option<&'a str>,
    pub app_folder: Option<&'a str>,
    pub depth_in_root: usize,
    pub pe: &'a PeMetadata,
    pub metadata_declared: bool,
}

/// Computes an explainable `ScoreBreakdown` per `docs/ARCHITECTURE.md` section 3.
pub fn score_candidate(input: &ScoringInput<'_>) -> ScoreBreakdown {
    let pe_gui_points = match input.pe.subsystem {
        PeSubsystem::WindowsGui => 40,
        PeSubsystem::WindowsCui => -30,
        PeSubsystem::Other(_) => 0,
    };

    let icon_points = if input.pe.has_icon_resource { 25 } else { -20 };
    let version_info_points = if input.pe.version.has_any() { 10 } else { 0 };

    let name_affinity_points = if has_folder_affinity(input.file_stem, input.parent_folder)
        || has_folder_affinity(input.file_stem, input.app_folder)
    {
        20
    } else {
        0
    };

    // depth_in_root: 1 = direct child of portable root, 2 = <root>/<AppDir>/<app.exe>, etc.
    let relative_depth = input.depth_in_root.saturating_sub(1);
    let depth_points = if relative_depth <= 1 {
        15
    } else {
        15 - ((relative_depth - 1) as i32) * 10
    };

    let metadata_override_points = if input.metadata_declared { 100 } else { 0 };

    ScoreBreakdown {
        pe_gui_points,
        icon_points,
        version_info_points,
        name_affinity_points,
        depth_points,
        metadata_override_points,
    }
}

fn has_folder_affinity(file_stem: &str, folder: Option<&str>) -> bool {
    let Some(folder) = folder else {
        return false;
    };
    let stem_norm = normalize_ident(file_stem);
    let folder_norm = normalize_ident(folder);
    if stem_norm.len() < 3 || folder_norm.len() < 3 {
        return false;
    }
    stem_norm == folder_norm || stem_norm.contains(&folder_norm) || folder_norm.contains(&stem_norm)
}

fn normalize_ident(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pe::{PeArch, VersionStrings};

    #[test]
    fn scores_typical_gui_portable_app_above_threshold() {
        let pe = PeMetadata {
            arch: PeArch::X64,
            subsystem: PeSubsystem::WindowsGui,
            has_icon_resource: true,
            version: VersionStrings {
                product_name: Some("PotPlayer".into()),
                ..Default::default()
            },
        };
        let score = score_candidate(&ScoringInput {
            file_stem: "PotPlayerMini64",
            parent_folder: Some("PotPlayer"),
            app_folder: Some("PotPlayer"),
            depth_in_root: 2,
            pe: &pe,
            metadata_declared: false,
        });
        assert_eq!(score.total(), 110);
        assert!(score.total() >= PASS_THRESHOLD);
    }

    #[test]
    fn rejects_iconless_cui_helper_buried_deep() {
        let pe = PeMetadata {
            arch: PeArch::X86,
            subsystem: PeSubsystem::WindowsCui,
            has_icon_resource: false,
            version: VersionStrings::default(),
        };
        let score = score_candidate(&ScoringInput {
            file_stem: "worker",
            parent_folder: Some("bin"),
            app_folder: Some("SomeTool"),
            depth_in_root: 4,
            pe: &pe,
            metadata_declared: false,
        });
        assert!(score.total() < PASS_THRESHOLD);
    }
}
