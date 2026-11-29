use gpui_kit::{App, KeyBinding};

gpui_kit::actions!(
    rdp_manager,
    [
        FocusSearch,
        NewConnection,
        RefreshPing,
        CloseModal,
        QuitApp
    ]
);

pub fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("ctrl-k", FocusSearch, None),
        KeyBinding::new("ctrl-n", NewConnection, None),
        KeyBinding::new("f5", RefreshPing, None),
        KeyBinding::new("escape", CloseModal, None),
    ]);
}
