mod signals;
mod synonyms;

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use sling_core::{AppEntry, AppId, DeduplicationPolicy, SourceKind};

pub(crate) use self::signals::is_boilerplate_desc;
use self::signals::{EditionQualifiers, extract_signals};

/// Transparent audit record describing a duplicate source folded into a winning entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DedupMergeRecord {
    pub winner_id: AppId,
    pub winner_name: String,
    pub winner_source: SourceKind,
    pub loser_name: String,
    pub loser_source: SourceKind,
}

/// Result of canonical cross-source deduplication ready for SQLite persistence.
#[derive(Clone, Debug, Default)]
pub struct DedupResult {
    pub entries: Vec<AppEntry>,
    /// Direct `(loser_id, winner_id)` pairs for lossless SQLite user-equity migration.
    pub merged_ids: Vec<(AppId, AppId)>,
    /// Human-readable merge records surfaced in Settings so users can audit collapsed duplicates.
    pub merges: Vec<DedupMergeRecord>,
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
            merges: Vec::new(),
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
    let mut merges = Vec::new();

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
                merges.push(DedupMergeRecord {
                    winner_id: winner.id.clone(),
                    winner_name: winner.name.clone(),
                    winner_source: winner.source,
                    loser_name: loser.name,
                    loser_source: loser.source,
                });
                merged_ids.push((loser.id, winner.id.clone()));
            }
        }
        out_entries.push(winner);
    }

    DedupResult {
        entries: out_entries,
        merged_ids,
        merges,
    }
}

fn merge_compatible_buckets(dsu: &mut ClusterDsu, buckets: impl Iterator<Item = Vec<usize>>) {
    let mut lists: Vec<Vec<usize>> = buckets.filter(|b| b.len() > 1).collect();
    lists.sort_by_key(|b| b[0]);
    for mut bucket in lists {
        bucket.sort_unstable();
        // Partition by release channel first (`None`, `Some("insiders")`, `Some("canary")`, ...).
        let mut by_channel: HashMap<Option<&'static str>, Vec<usize>> = HashMap::new();
        for idx in bucket {
            let ch = dsu.qualifiers_of(idx).channel;
            by_channel.entry(ch).or_default().push(idx);
        }
        let mut channel_groups: Vec<Vec<usize>> =
            by_channel.into_values().filter(|g| g.len() > 1).collect();
        channel_groups.sort_by_key(|g| g[0]);

        for group in channel_groups {
            let mut by_ver: HashMap<String, Vec<usize>> = HashMap::new();
            let mut unversioned: Vec<usize> = Vec::new();
            for idx in group {
                if let Some(ver) = dsu.qualifiers_of(idx).explicit_version.clone() {
                    by_ver.entry(ver).or_default().push(idx);
                } else {
                    unversioned.push(idx);
                }
            }

            if by_ver.len() <= 1 {
                // Unambiguous (0 or 1 explicit version in this channel, e.g. `Rufus` + `Rufus 4.5`).
                let mut all: Vec<usize> =
                    by_ver.into_values().flatten().chain(unversioned).collect();
                all.sort_unstable();
                if let Some(&anchor) = all.first() {
                    for &other in &all[1..] {
                        dsu.try_union_compatible(anchor, other);
                    }
                }
                continue;
            }

            // Multiple side-by-side explicit versions exist (e.g. `Python 3.11` & `Python 3.12`):
            // 1) Merge entries sharing the same explicit version.
            let mut ver_anchors: HashMap<String, usize> = HashMap::new();
            let mut ver_pairs: Vec<(String, Vec<usize>)> = by_ver.into_iter().collect();
            ver_pairs.sort_by(|a, b| a.0.cmp(&b.0));
            for (ver, members) in ver_pairs {
                let anchor = members[0];
                for &other in &members[1..] {
                    dsu.try_union_compatible(anchor, other);
                }
                ver_anchors.insert(ver, anchor);
            }

            // 2) Match unversioned entries ONLY when their `metadata_version` (`entry.version`)
            //    unambiguously matches one of the explicit versions; otherwise keep ambiguous
            //    unversioned entries separate so they never overwrite the wrong side-by-side version.
            let mut ambiguous: Vec<usize> = Vec::new();
            for idx in unversioned {
                if let Some(meta_ver) = dsu.qualifiers_of(idx).metadata_version.clone()
                    && let Some(&anchor) = ver_anchors.get(&meta_ver)
                {
                    dsu.try_union_compatible(anchor, idx);
                } else {
                    ambiguous.push(idx);
                }
            }
            if let Some(&anchor) = ambiguous.first() {
                for &other in &ambiguous[1..] {
                    dsu.try_union_compatible(anchor, other);
                }
            }
        }
    }
}

/// Orders candidates with the best winner first (`Ordering::Less`).
fn compare_candidates(a: &AppEntry, b: &AppEntry, policy: DeduplicationPolicy) -> Ordering {
    is_installer_icon_stub(a)
        .cmp(&is_installer_icon_stub(b))
        .then_with(|| source_rank(b, policy).cmp(&source_rank(a, policy)))
        .then_with(|| is_scoop_shim(a).cmp(&is_scoop_shim(b)))
        .then_with(|| is_lnk_launch(a).cmp(&is_lnk_launch(b)))
        .then_with(|| metadata_richness(b).cmp(&metadata_richness(a)))
        .then_with(|| a.id.as_str().cmp(b.id.as_str()))
}

fn is_installer_icon_stub(entry: &AppEntry) -> bool {
    if entry.tags.iter().any(|t| t == "msi-unresolved") {
        return true;
    }
    let norm = entry
        .effective_target_path()
        .to_string_lossy()
        .replace('/', "\\")
        .to_ascii_lowercase();
    norm.contains(r"\windows\installer\{") || norm.contains(r"\microsoft\installer\{")
}

fn source_rank(entry: &AppEntry, policy: DeduplicationPolicy) -> u8 {
    let is_uninstall = is_uninstall_fallback_entry(entry);
    let is_registry = is_registry_entry(entry);
    match policy {
        DeduplicationPolicy::PortableFirst | DeduplicationPolicy::ExactPathOnly => {
            match entry.source {
                SourceKind::Portable => 6,
                SourceKind::Scoop => 5,
                SourceKind::Installed if !is_registry => 4,
                SourceKind::Uwp => 3,
                SourceKind::Installed if !is_uninstall => 2,
                SourceKind::Installed => 1,
                SourceKind::Command => 0,
            }
        }
        DeduplicationPolicy::InstalledFirst => match entry.source {
            SourceKind::Installed if !is_registry => 6,
            SourceKind::Uwp => 5,
            SourceKind::Scoop => 4,
            SourceKind::Portable => 3,
            SourceKind::Installed if !is_uninstall => 2,
            SourceKind::Installed => 1,
            SourceKind::Command => 0,
        },
    }
}

pub(crate) fn is_registry_entry(entry: &AppEntry) -> bool {
    is_uninstall_fallback_entry(entry)
        || (entry.source == SourceKind::Installed
            && (entry.id.as_str().starts_with("apppath::")
                || entry.tags.iter().any(|t| t == "registry")))
}

pub(crate) fn is_uninstall_fallback_entry(entry: &AppEntry) -> bool {
    entry.source == SourceKind::Installed
        && (entry.id.as_str().starts_with("uninstall::")
            || entry.tags.iter().any(|t| t == "uninstall-fallback"))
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

    fn qualifiers_of(&mut self, x: usize) -> &EditionQualifiers {
        let r = self.find(x);
        &self.qualifiers[r]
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
        let mut py_generic = mk(
            "scoop::python::python.exe",
            SourceKind::Scoop,
            "Python",
            r"C:\scoop\apps\python\current\python.exe",
        );
        py_generic.version = Some("3.12.4".into());
        let py_ambiguous = mk(
            "portable::r1::py/python.exe",
            SourceKind::Portable,
            "Python",
            r"D:\Portable\Python\python.exe",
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
                py_generic.clone(),
                py_ambiguous.clone(),
                fs_viewer,
                fs_capture,
            ],
            DeduplicationPolicy::PortableFirst,
        );
        // Chrome + Canary + YouTube PWA (3)
        // + Python 3.11 (untouched!) + Python 3.12 (merged with Scoop 3.12.4 via metadata_version!)
        // + ambiguous unversioned Portable Python (kept separate, never overwrites 3.11!)
        // + 2 FastStone tools = 8
        assert_eq!(res.entries.len(), 8);
        assert!(res.entries.iter().any(|e| e.name.contains("Canary")));
        assert!(res.entries.iter().any(|e| e.name == "YouTube"));
        assert!(res.entries.iter().any(|e| e.id == py311.id));
        assert!(res.entries.iter().any(|e| e.id == py_generic.id));
        assert!(res.entries.iter().any(|e| e.id == py_ambiguous.id));
        assert!(!res.entries.iter().any(|e| e.id == py312.id));
        assert!(
            res.entries
                .iter()
                .any(|e| e.name == "FastStone Image Viewer")
        );
        assert!(res.entries.iter().any(|e| e.name == "FastStone Capture"));
    }

    #[test]
    fn registry_and_uwp_boilerplate_never_overwrite_winner_description() {
        let mut portable = mk(
            "portable::r1::wechat/wechat.exe",
            SourceKind::Portable,
            "WeChat",
            r"D:\Portable\WeChat\WeChat.exe",
        );
        portable.description = "Portable app discovered in Apps".into();
        let mut reg = mk(
            "apppath::wechat.exe",
            SourceKind::Installed,
            "Wechat",
            r"C:\Program Files\Tencent\WeChat\WeChat.exe",
        );
        reg.description = "Registered in Windows App Paths (WeChat.exe)".into();
        let mut uwp = mk(
            "uwp::tencent.wechat",
            SourceKind::Uwp,
            "微信",
            r"shell:AppsFolder\Tencent.WeChat_8wekyb3d8bbwe!App",
        );
        uwp.description =
            "Windows Store / MSIX packaged app (Tencent.WeChat_8wekyb3d8bbwe!App)".into();

        let res = deduplicate_entries(
            vec![portable.clone(), reg, uwp],
            DeduplicationPolicy::PortableFirst,
        );
        assert_eq!(res.entries.len(), 1);
        assert_eq!(res.entries[0].id, portable.id);
        assert_eq!(
            res.entries[0].description,
            "Portable app discovered in Apps"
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

    #[test]
    fn msi_advertised_lnk_collapses_in_exact_path_mode_and_icon_stub_never_beats_real_exe() {
        let mut msi_lnk = mk(
            "lnk::craft-anything",
            SourceKind::Installed,
            "Craft Anything",
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Craft Anything.lnk",
        );
        msi_lnk.resolved_target = Some(PathBuf::from(
            r"C:\Program Files\Craft Anything\craft-anything.exe",
        ));
        let mut reg_exe = mk(
            "apppath::craft-anything.exe",
            SourceKind::Installed,
            "Craft-anything",
            r"C:\Program Files\Craft Anything\craft-anything.exe",
        );
        reg_exe.version = Some("0.7.0".into());

        // Under ExactPathOnly, resolved MSI target must merge cleanly with Registry App Paths.
        let exact = deduplicate_entries(
            vec![msi_lnk.clone(), reg_exe.clone()],
            DeduplicationPolicy::ExactPathOnly,
        );
        assert_eq!(exact.entries.len(), 1);
        assert_eq!(exact.entries[0].id, msi_lnk.id);
        assert_eq!(exact.entries[0].version.as_deref(), Some("0.7.0"));

        // If an unresolved Start Menu entry points directly to a `\Windows\Installer\{GUID}\` icon
        // stub, a genuine executable in Registry must win even though Start Menu normally outranks it.
        let bad_stub = mk(
            "lnk::broken-stub",
            SourceKind::Installed,
            "Craft Anything",
            r"C:\Windows\Installer\{379F6B6F-6C47-45B1-8B46-64BBB9190AAD}\CraftAnythingIcon.exe",
        );
        let fallback = deduplicate_entries(
            vec![bad_stub, reg_exe.clone()],
            DeduplicationPolicy::PortableFirst,
        );
        assert_eq!(fallback.entries.len(), 1);
        assert_eq!(
            fallback.entries[0].id.as_str(),
            "apppath::craft-anything.exe"
        );
        // An unresolved MSI Start Menu `.lnk` tagged `msi-unresolved` must also be demoted below
        // a genuine Registry executable in Tier-2 dedup.
        let mut unresolved_msi_lnk = mk(
            "lnk::unresolved-msi",
            SourceKind::Installed,
            "Craft Anything",
            r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Craft Anything.lnk",
        );
        unresolved_msi_lnk.tags.push("msi-unresolved".into());
        let fallback_tag = deduplicate_entries(
            vec![unresolved_msi_lnk, reg_exe],
            DeduplicationPolicy::PortableFirst,
        );
        assert_eq!(fallback_tag.entries.len(), 1);
        assert_eq!(
            fallback_tag.entries[0].id.as_str(),
            "apppath::craft-anything.exe"
        );
    }

    #[test]
    fn direct_start_menu_exe_beats_parameterized_lnk_and_uninstall_fallback_yields_to_primary_sources()
     {
        // Even if a parameterized Start Menu `.lnk` has a richer custom description and extra alias,
        // the direct no-arg Start Menu `.exe` must win within the same source rank.
        let firefox_direct = mk(
            "lnk::firefox-main",
            SourceKind::Installed,
            "Firefox",
            r"C:\Program Files\Mozilla Firefox\firefox.exe",
        );
        let mut firefox_param_lnk = mk(
            "lnk::firefox-safe-mode",
            SourceKind::Installed,
            "Firefox Safe Mode",
            r"C:\StartMenu\Firefox Safe Mode.lnk",
        );
        firefox_param_lnk.resolved_target = Some(PathBuf::from(
            r"C:\Program Files\Mozilla Firefox\firefox.exe",
        ));
        firefox_param_lnk.description = "Launch Firefox in Troubleshoot Mode".into();
        firefox_param_lnk.aliases.push("firefox".into());

        let same_rank = deduplicate_entries(
            vec![firefox_param_lnk, firefox_direct.clone()],
            DeduplicationPolicy::ExactPathOnly,
        );
        assert_eq!(same_rank.entries.len(), 1);
        assert_eq!(same_rank.entries[0].id, firefox_direct.id);
        assert_eq!(same_rank.entries[0].name, "Firefox");

        // Uninstall fallback must always yield to Start Menu and Registry App Paths on the same
        // `.exe` (even in ExactPathOnly), while donating its version metadata cleanly.
        let mut uninstall_fb = mk(
            "uninstall::firefox-hash",
            SourceKind::Installed,
            "Mozilla Firefox",
            r"C:\Program Files\Mozilla Firefox\firefox.exe",
        );
        uninstall_fb.tags = vec![
            "installed".into(),
            "registry".into(),
            "uninstall-fallback".into(),
        ];
        uninstall_fb.description =
            "Installed application registered in Windows Uninstall (HKLM64)".into();
        uninstall_fb.version = Some("151.0.2".into());

        let apppath = mk(
            "apppath::firefox.exe",
            SourceKind::Installed,
            "Firefox",
            r"C:\Program Files\Mozilla Firefox\firefox.exe",
        );

        let vs_apppath = deduplicate_entries(
            vec![uninstall_fb.clone(), apppath.clone()],
            DeduplicationPolicy::ExactPathOnly,
        );
        assert_eq!(vs_apppath.entries.len(), 1);
        assert_eq!(vs_apppath.entries[0].id, apppath.id);
        assert_eq!(vs_apppath.entries[0].version.as_deref(), Some("151.0.2"));

        let vs_sm = deduplicate_entries(
            vec![uninstall_fb, firefox_direct.clone()],
            DeduplicationPolicy::ExactPathOnly,
        );
        assert_eq!(vs_sm.entries.len(), 1);
        assert_eq!(vs_sm.entries[0].id, firefox_direct.id);
        assert_eq!(vs_sm.entries[0].version.as_deref(), Some("151.0.2"));
    }
}
