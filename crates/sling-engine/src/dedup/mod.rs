mod signals;
mod synonyms;

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use sling_core::{AppEntry, AppId, DeduplicationPolicy, SourceKind};

use self::signals::{EditionQualifiers, extract_signals, is_boilerplate_desc};

/// Result of canonical cross-source deduplication ready for SQLite persistence.
#[derive(Clone, Debug, Default)]
pub struct DedupResult {
    pub entries: Vec<AppEntry>,
    /// Direct `(loser_id, winner_id)` pairs for lossless SQLite user-equity migration.
    pub merged_ids: Vec<(AppId, AppId)>,
}

/// Runs Sling's 3-stage canonical deduplication pipeline:
/// 1. Exact `AppId` collision drop
/// 2. Tier 1 unconditional physical-path equivalence (junction/shim/Squirrel-aware)
/// 3. Tier 2 logical app equivalence under `PortableFirst` / `InstalledFirst`
///    (skipped under `ExactPathOnly`, guarded by `distinct_instance`, edition channels,
///    and conflicting explicit versions)
/// 4. Policy-driven winner election + bilingual alias/metadata fusion
pub fn deduplicate_entries(entries: Vec<AppEntry>, policy: DeduplicationPolicy) -> DedupResult {
    // Stage 0: Preserve first occurrence on exact AppId collision.
    let mut seen_ids: HashSet<AppId> = HashSet::with_capacity(entries.len());
    let mut unique: Vec<AppEntry> = Vec::with_capacity(entries.len());
    for entry in entries {
        if seen_ids.insert(entry.id.clone()) {
            unique.push(entry);
        }
    }
    if unique.len() <= 1 {
        return DedupResult {
            entries: unique,
            merged_ids: Vec::new(),
        };
    }

    let mut canon_cache: HashMap<PathBuf, PathBuf> = HashMap::new();
    let sigs: Vec<_> = unique
        .iter()
        .map(|e| extract_signals(e, &mut canon_cache))
        .collect();
    let eligible: Vec<bool> = unique
        .iter()
        .map(|e| e.source != SourceKind::Command && !e.distinct_instance)
        .collect();

    let mut dsu = ClusterDsu::new(sigs.iter().map(|s| s.qualifiers.clone()).collect());

    // Stage 1 (Tier 1): Unconditional physical target path equivalence.
    let mut by_physical: HashMap<&str, usize> = HashMap::new();
    for (idx, sig) in sigs.iter().enumerate() {
        if !eligible[idx] {
            continue;
        }
        if let Some(key) = sig.physical_key.as_deref() {
            if let Some(&first) = by_physical.get(key) {
                dsu.union_unconditional(first, idx);
            } else {
                by_physical.insert(key, idx);
            }
        }
    }

    // Stage 2 (Tier 2): Logical app equivalence (skipped in `ExactPathOnly` mode).
    if policy != DeduplicationPolicy::ExactPathOnly {
        let mut by_canonical: HashMap<&'static str, Vec<usize>> = HashMap::new();
        let mut by_stem: HashMap<&str, Vec<usize>> = HashMap::new();
        let mut by_name: HashMap<&str, Vec<usize>> = HashMap::new();

        for (idx, sig) in sigs.iter().enumerate() {
            if !eligible[idx] {
                continue;
            }
            if let Some(canon) = sig.canonical_app {
                by_canonical.entry(canon).or_default().push(idx);
            }
            if let Some(stem) = sig.exe_stem.as_deref() {
                by_stem.entry(stem).or_default().push(idx);
            }
            if let Some(name) = sig.norm_name.as_deref() {
                by_name.entry(name).or_default().push(idx);
            }
        }

        // Process highest-confidence buckets first: canonical synonyms -> exe stem -> display name.
        merge_compatible_buckets(&mut dsu, by_canonical.into_values());
        merge_compatible_buckets(&mut dsu, by_stem.into_values());
        merge_compatible_buckets(&mut dsu, by_name.into_values());
    }

    // Collect clusters preserving first-seen order for clean output stability.
    let mut cluster_order: Vec<usize> = Vec::new();
    let mut clusters: HashMap<usize, Vec<usize>> = HashMap::new();
    for idx in 0..unique.len() {
        let root = dsu.find(idx);
        let bucket = clusters.entry(root).or_insert_with(|| {
            cluster_order.push(root);
            Vec::new()
        });
        bucket.push(idx);
    }

    let mut slots: Vec<Option<AppEntry>> = unique.into_iter().map(Some).collect();
    let mut out_entries = Vec::with_capacity(cluster_order.len());
    let mut merged_ids = Vec::new();

    for root in cluster_order {
        let Some(mut members) = clusters.remove(&root) else {
            continue;
        };
        if members.len() == 1 {
            if let Some(single) = slots[members[0]].take() {
                out_entries.push(single);
            }
            continue;
        }

        // Stage 3: Winner election & metadata fusion.
        members.sort_by(|&a, &b| {
            let ea = slots[a].as_ref().expect("valid cluster member");
            let eb = slots[b].as_ref().expect("valid cluster member");
            compare_candidates(ea, eb, policy)
        });
        let winner_idx = members[0];
        let mut winner = slots[winner_idx].take().expect("valid winner");

        for &loser_idx in &members[1..] {
            if let Some(loser) = slots[loser_idx].take() {
                fuse_loser_into_winner(&mut winner, &loser);
                merged_ids.push((loser.id, winner.id.clone()));
            }
        }
        out_entries.push(winner);
    }

    DedupResult {
        entries: out_entries,
        merged_ids,
    }
}

fn merge_compatible_buckets(dsu: &mut ClusterDsu, buckets: impl Iterator<Item = Vec<usize>>) {
    let mut lists: Vec<Vec<usize>> = buckets.filter(|b| b.len() > 1).collect();
    lists.sort_by_key(|b| b[0]);
    for mut bucket in lists {
        bucket.sort_unstable();
        for i in 0..bucket.len() {
            for j in (i + 1)..bucket.len() {
                dsu.try_union_compatible(bucket[i], bucket[j]);
            }
        }
    }
}

/// Orders candidates with the best winner first (`Ordering::Less`).
fn compare_candidates(a: &AppEntry, b: &AppEntry, policy: DeduplicationPolicy) -> Ordering {
    source_rank(b, policy)
        .cmp(&source_rank(a, policy))
        .then_with(|| is_scoop_shim(a).cmp(&is_scoop_shim(b)))
        .then_with(|| metadata_richness(b).cmp(&metadata_richness(a)))
        .then_with(|| is_lnk_launch(a).cmp(&is_lnk_launch(b)))
        .then_with(|| a.id.as_str().cmp(b.id.as_str()))
}

fn source_rank(entry: &AppEntry, policy: DeduplicationPolicy) -> u8 {
    let is_registry = is_registry_entry(entry);
    match policy {
        DeduplicationPolicy::PortableFirst | DeduplicationPolicy::ExactPathOnly => {
            match entry.source {
                SourceKind::Portable => 5,
                SourceKind::Scoop => 4,
                SourceKind::Installed if !is_registry => 3,
                SourceKind::Uwp => 2,
                SourceKind::Installed => 1,
                SourceKind::Command => 0,
            }
        }
        DeduplicationPolicy::InstalledFirst => match entry.source {
            SourceKind::Installed if !is_registry => 5,
            SourceKind::Uwp => 4,
            SourceKind::Scoop => 3,
            SourceKind::Portable => 2,
            SourceKind::Installed => 1,
            SourceKind::Command => 0,
        },
    }
}

fn is_registry_entry(entry: &AppEntry) -> bool {
    entry.source == SourceKind::Installed
        && (entry.id.as_str().starts_with("apppath::")
            || entry.tags.iter().any(|t| t == "registry"))
}

fn is_scoop_shim(entry: &AppEntry) -> bool {
    entry.source == SourceKind::Scoop
        && (entry.id.as_str().starts_with("scoop::shim::")
            || entry.tags.iter().any(|t| t == "shim"))
}

fn is_lnk_launch(entry: &AppEntry) -> bool {
    entry
        .target_path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("lnk"))
}

fn metadata_richness(entry: &AppEntry) -> i32 {
    let mut score = 0;
    if entry
        .version
        .as_deref()
        .is_some_and(|v| !v.trim().is_empty())
    {
        score += 20;
    }
    if !is_boilerplate_desc(&entry.description) {
        score += 15;
    }
    if let Some(pe) = &entry.score {
        score += 10 + pe.total().clamp(0, 150) / 10;
    }
    if !entry.aliases.is_empty() {
        score += 5;
    }
    score
}

fn fuse_loser_into_winner(winner: &mut AppEntry, loser: &AppEntry) {
    let clean_loser_name = loser
        .name
        .trim()
        .strip_suffix(" (Scoop)")
        .unwrap_or(loser.name.trim())
        .trim();
    push_unique_alias(winner, clean_loser_name);
    for alias in &loser.aliases {
        push_unique_alias(winner, alias.trim());
    }
    if winner.version.is_none() && loser.version.is_some() {
        winner.version = loser.version.clone();
    }
    if is_boilerplate_desc(&winner.description) && !is_boilerplate_desc(&loser.description) {
        winner.description = loser.description.clone();
    }
    if winner.score.is_none() && loser.score.is_some() {
        winner.score = loser.score.clone();
    }
    if winner.category.is_none() && loser.category.is_some() {
        winner.category = loser.category.clone();
    }
}

fn push_unique_alias(winner: &mut AppEntry, candidate: &str) {
    if candidate.is_empty() || candidate.eq_ignore_ascii_case(&winner.name) {
        return;
    }
    if !winner
        .aliases
        .iter()
        .any(|existing| existing.eq_ignore_ascii_case(candidate))
    {
        winner.aliases.push(candidate.to_string());
    }
}

struct ClusterDsu {
    parent: Vec<usize>,
    qualifiers: Vec<EditionQualifiers>,
}

impl ClusterDsu {
    fn new(qualifiers: Vec<EditionQualifiers>) -> Self {
        let len = qualifiers.len();
        Self {
            parent: (0..len).collect(),
            qualifiers,
        }
    }

    fn find(&mut self, mut x: usize) -> usize {
        while self.parent[x] != x {
            let gp = self.parent[self.parent[x]];
            self.parent[x] = gp;
            x = gp;
        }
        x
    }

    fn union_unconditional(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return;
        }
        let (keep, drop) = if ra < rb { (ra, rb) } else { (rb, ra) };
        let drop_q = self.qualifiers[drop].clone();
        self.qualifiers[keep].merge_from(&drop_q);
        self.parent[drop] = keep;
    }

    fn try_union_compatible(&mut self, a: usize, b: usize) -> bool {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return true;
        }
        if !self.qualifiers[ra].compatible_with(&self.qualifiers[rb]) {
            return false;
        }
        let (keep, drop) = if ra < rb { (ra, rb) } else { (rb, ra) };
        let drop_q = self.qualifiers[drop].clone();
        self.qualifiers[keep].merge_from(&drop_q);
        self.parent[drop] = keep;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk(id: &str, source: SourceKind, name: &str, target: &str) -> AppEntry {
        let mut tags = Vec::new();
        if source == SourceKind::Installed {
            if id.starts_with("apppath::") {
                tags.push("registry".into());
            } else {
                tags.push("start-menu".into());
            }
        }
        AppEntry {
            id: AppId::new(id),
            source,
            name: name.into(),
            subtitle: target.into(),
            description: "Start Menu application".into(),
            target_path: PathBuf::from(target),
            working_dir: PathBuf::from(r"C:\Apps"),
            version: None,
            aliases: Vec::new(),
            category: None,
            tags,
            icon_key: None,
            score: None,
            usb_relative: source == SourceKind::Portable,
            resolved_target: None,
            distinct_instance: false,
        }
    }

    #[test]
    fn portable_first_and_installed_first_collapse_duplicates_and_fuse_bilingual_aliases() {
        let mut start_menu = mk(
            "lnk::wechat",
            SourceKind::Installed,
            "微信",
            r"C:\Program Files\Tencent\WeChat\WeChat.exe",
        );
        start_menu.description = "Tencent WeChat desktop client".into();
        let mut portable = mk(
            "portable::r1::wechat/wechat.exe",
            SourceKind::Portable,
            "WeChat",
            r"D:\Portable\WeChat\WeChat.exe",
        );
        portable.version = Some("3.9.10".into());
        let uwp = mk(
            "uwp::tencent.wechat",
            SourceKind::Uwp,
            "微信",
            r"shell:AppsFolder\Tencent.WeChat_8wekyb3d8bbwe!App",
        );

        let pf = deduplicate_entries(
            vec![start_menu.clone(), portable.clone(), uwp.clone()],
            DeduplicationPolicy::PortableFirst,
        );
        assert_eq!(pf.entries.len(), 1);
        assert_eq!(pf.entries[0].id, portable.id);
        assert!(pf.entries[0].aliases.iter().any(|a| a == "微信"));
        assert_eq!(pf.entries[0].description, "Tencent WeChat desktop client");
        assert_eq!(pf.merged_ids.len(), 2);

        let inf = deduplicate_entries(
            vec![start_menu.clone(), portable.clone(), uwp.clone()],
            DeduplicationPolicy::InstalledFirst,
        );
        assert_eq!(inf.entries.len(), 1);
        assert_eq!(inf.entries[0].id, start_menu.id);
        assert!(inf.entries[0].aliases.iter().any(|a| a == "WeChat"));
        assert_eq!(inf.entries[0].version.as_deref(), Some("3.9.10"));

        let exact = deduplicate_entries(
            vec![start_menu, portable, uwp],
            DeduplicationPolicy::ExactPathOnly,
        );
        assert_eq!(exact.entries.len(), 3);
    }

    #[test]
    fn tier1_physical_dedup_collapses_same_exe_scoop_shim_and_squirrel_in_all_policies() {
        let start_menu = mk(
            "lnk::scoop-ev",
            SourceKind::Installed,
            "Everything",
            r"C:\Users\me\scoop\apps\everything\current\Everything.exe",
        );
        let mut scoop = mk(
            "scoop::everything::everything.exe",
            SourceKind::Scoop,
            "Everything",
            r"C:/Users/me/scoop/apps/everything/current/Everything.exe",
        );
        scoop.version = Some("1.4.1".into());
        let mut shim = mk(
            "scoop::shim::everything",
            SourceKind::Scoop,
            "everything (Scoop)",
            r"C:\Users\me\scoop\shims\everything.exe",
        );
        shim.tags.push("shim".into());
        shim.resolved_target = Some(PathBuf::from(
            r"C:\Users\me\scoop\apps\everything\current\Everything.exe",
        ));

        let res = deduplicate_entries(
            vec![start_menu, scoop.clone(), shim],
            DeduplicationPolicy::ExactPathOnly,
        );
        assert_eq!(res.entries.len(), 1);
        assert_eq!(res.entries[0].id, scoop.id);
        assert_eq!(res.merged_ids.len(), 2);

        // Squirrel Update.exe shortcut collapses with its real app-* executable.
        let mut discord_lnk = mk(
            "lnk::discord",
            SourceKind::Installed,
            "Discord",
            r"C:\Users\me\AppData\Roaming\Microsoft\Windows\Start Menu\Programs\Discord.lnk",
        );
        discord_lnk.resolved_target = Some(PathBuf::from(
            r"C:\Users\me\AppData\Local\Discord\app-1.0.9163\Discord.exe",
        ));
        let discord_direct = mk(
            "apppath::discord.exe",
            SourceKind::Installed,
            "Discord",
            r"C:\Users\me\AppData\Local\Discord\app-1.0.9163\Discord.exe",
        );
        let sq = deduplicate_entries(
            vec![discord_lnk.clone(), discord_direct],
            DeduplicationPolicy::ExactPathOnly,
        );
        assert_eq!(sq.entries.len(), 1);
        assert_eq!(sq.entries[0].id, discord_lnk.id);
    }

    #[test]
    fn never_merges_distinct_pwas_channels_versions_or_related_suites() {
        let chrome = mk(
            "lnk::chrome",
            SourceKind::Installed,
            "Google Chrome",
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
        );
        let chrome_canary = mk(
            "lnk::chrome-canary",
            SourceKind::Installed,
            "Google Chrome Canary",
            r"C:\Users\me\AppData\Local\Google\Chrome SxS\Application\chrome.exe",
        );
        let mut yt_pwa = mk(
            "lnk::pwa-yt",
            SourceKind::Installed,
            "YouTube",
            r"C:\StartMenu\YouTube.lnk",
        );
        yt_pwa.resolved_target = Some(PathBuf::from(
            r"C:\Program Files\Google\Chrome\Application\chrome_proxy.exe",
        ));
        yt_pwa.distinct_instance = true;

        let py311 = mk(
            "lnk::py311",
            SourceKind::Installed,
            "Python 3.11 (64-bit)",
            r"C:\Python311\python.exe",
        );
        let py312 = mk(
            "lnk::py312",
            SourceKind::Installed,
            "Python 3.12 (64-bit)",
            r"C:\Python312\python.exe",
        );
        let py_generic = mk(
            "scoop::python::python.exe",
            SourceKind::Scoop,
            "Python",
            r"C:\scoop\apps\python\current\python.exe",
        );

        let fs_viewer = mk(
            "portable::r1::fs/fsviewer.exe",
            SourceKind::Portable,
            "FastStone Image Viewer",
            r"D:\Portable\FS\FSViewer.exe",
        );
        let fs_capture = mk(
            "portable::r1::fs/fscapture.exe",
            SourceKind::Portable,
            "FastStone Capture",
            r"D:\Portable\FS\FSCapture.exe",
        );

        let res = deduplicate_entries(
            vec![
                chrome,
                chrome_canary,
                yt_pwa,
                py311.clone(),
                py312.clone(),
                py_generic,
                fs_viewer,
                fs_capture,
            ],
            DeduplicationPolicy::PortableFirst,
        );
        // Chrome + Canary + YouTube PWA (3) + Python 3.11 & 3.12 (2; generic merges with 3.11 but NEVER bridges 3.11 & 3.12!) + 2 FastStone tools = 7
        assert_eq!(res.entries.len(), 7);
        assert!(res.entries.iter().any(|e| e.name.contains("Canary")));
        assert!(res.entries.iter().any(|e| e.name == "YouTube"));
        assert!(
            res.entries
                .iter()
                .any(|e| e.name == "FastStone Image Viewer")
        );
        assert!(res.entries.iter().any(|e| e.name == "FastStone Capture"));
        assert!(
            res.entries
                .iter()
                .filter(|e| e.name.contains("Python"))
                .count()
                == 2
        );
    }

    #[test]
    fn merges_potplayer_and_rufus_variants_across_portable_and_start_menu() {
        let pot_sm = mk(
            "lnk::potplayer",
            SourceKind::Installed,
            "PotPlayer",
            r"C:\Program Files\DAUM\PotPlayer\PotPlayerMini64.exe",
        );
        let pot_port = mk(
            "portable::r1::pot/potplayer64.exe",
            SourceKind::Portable,
            "PotPlayer Portable",
            r"D:\Portable\PotPlayer\PotPlayer64.exe",
        );
        let rufus_sm = mk(
            "lnk::rufus",
            SourceKind::Installed,
            "Rufus",
            r"C:\Apps\Rufus\rufus.exe",
        );
        let rufus_port = mk(
            "portable::r1::rufus/rufus-4.5p.exe",
            SourceKind::Portable,
            "Rufus 4.5",
            r"D:\Portable\Rufus\rufus-4.5p.exe",
        );

        let res = deduplicate_entries(
            vec![pot_sm, pot_port.clone(), rufus_sm, rufus_port.clone()],
            DeduplicationPolicy::PortableFirst,
        );
        assert_eq!(res.entries.len(), 2);
        assert_eq!(res.entries[0].id, pot_port.id);
        assert_eq!(res.entries[1].id, rufus_port.id);
    }
}
