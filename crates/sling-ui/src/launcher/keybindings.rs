use gpui_kit::{App, KeyBinding, actions};

actions!(
    sling,
    [
        SelectUp,
        SelectDown,
        SelectLeft,
        SelectRight,
        ConfirmItem,
        RunAsAdminAction,
        EscapeAction,
        NextFilter,
        PrevFilter,
        ToggleActions,
        ToggleInspector,
        ToggleGrid,
        OpenSettings,
        TogglePin,
        ToggleTheme,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        EditMetadata,
        OpenFolderAction,
        HideAppAction,
        CopyPathAction,
        UninstallAppAction,
        QuitApp,
    ]
);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("up", SelectUp, Some("SlingLauncher")),
        KeyBinding::new("down", SelectDown, Some("SlingLauncher")),
        KeyBinding::new("left", SelectLeft, Some("SlingLauncher")),
        KeyBinding::new("right", SelectRight, Some("SlingLauncher")),
        KeyBinding::new("ctrl-shift-enter", RunAsAdminAction, Some("SlingLauncher")),
        KeyBinding::new("ctrl-p", TogglePin, Some("SlingLauncher")),
        KeyBinding::new("ctrl-e", EditMetadata, Some("SlingLauncher")),
        KeyBinding::new("ctrl-o", OpenFolderAction, Some("SlingLauncher")),
        KeyBinding::new("ctrl-h", HideAppAction, Some("SlingLauncher")),
        KeyBinding::new("ctrl-shift-c", CopyPathAction, Some("SlingLauncher")),
        KeyBinding::new(
            "ctrl-shift-delete",
            UninstallAppAction,
            Some("SlingLauncher"),
        ),
        KeyBinding::new("ctrl-k", ToggleActions, Some("SlingLauncher")),
        KeyBinding::new("ctrl-i", ToggleInspector, Some("SlingLauncher")),
        KeyBinding::new("ctrl-g", ToggleGrid, Some("SlingLauncher")),
        KeyBinding::new("ctrl-,", OpenSettings, Some("SlingLauncher")),
        KeyBinding::new("ctrl-t", ToggleTheme, Some("SlingLauncher")),
        KeyBinding::new("ctrl-=", ZoomIn, Some("SlingLauncher")),
        KeyBinding::new("ctrl--", ZoomOut, Some("SlingLauncher")),
        KeyBinding::new("ctrl-0", ZoomReset, Some("SlingLauncher")),
        KeyBinding::new("tab", NextFilter, Some("SlingLauncher")),
        KeyBinding::new("shift-tab", PrevFilter, Some("SlingLauncher")),
        KeyBinding::new("enter", ConfirmItem, Some("SlingLauncher")),
        KeyBinding::new("escape", EscapeAction, Some("SlingLauncher")),
        KeyBinding::new("ctrl-q", QuitApp, Some("SlingLauncher")),
    ]);
}
