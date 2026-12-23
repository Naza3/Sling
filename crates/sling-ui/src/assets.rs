use gpui_kit::assets::icon_assets;

// Selective icon bundle (ADR-03): embeds only the exact UI icons needed by Sling
// instead of `AllAssets`, keeping binary size and idle RAM lean.
icon_assets!(
    pub SlingAssets,
    [
        Archive,
        ArrowDown,
        ArrowLeft,
        ArrowRight,
        ArrowUp,
        Calculator,
        Check,
        CircleX,
        Close,
        CodeXml,
        Command,
        Copy,
        Cpu,
        Eye,
        EyeOff,
        FileCode,
        FolderOpen,
        FolderPlus,
        GitBranch,
        Globe,
        GripVertical,
        Image,
        Info,
        KeyRound,
        LayoutGrid,
        List,
        Lock,
        Maximize2,
        Minimize2,
        Moon,
        Music,
        Palette,
        PanelRight,
        Pencil,
        Pin,
        Play,
        Plus,
        Power,
        Rocket,
        Search,
        Settings,
        Shield,
        SlidersHorizontal,
        Sparkles,
        Sun,
        Tag,
        Terminal,
        Trash,
        Usb,
        Video,
        X,
        Zap,
    ]
);

#[cfg(test)]
mod tests {
    use gpui_kit::AssetSource as _;
    use gpui_kit::assets::IconName;

    use super::SlingAssets;

    #[test]
    fn selective_assets_serve_required_icons_and_reject_unlisted() {
        assert!(
            SlingAssets
                .load(&IconName::Search.path())
                .unwrap()
                .is_some()
        );
        assert!(
            SlingAssets
                .load(&IconName::CircleX.path())
                .unwrap()
                .is_some()
        );
        assert!(
            SlingAssets
                .load(&IconName::Rocket.path())
                .unwrap()
                .is_some()
        );
        assert!(
            SlingAssets
                .load("icons/non-existent.svg")
                .unwrap()
                .is_none()
        );
    }
}
