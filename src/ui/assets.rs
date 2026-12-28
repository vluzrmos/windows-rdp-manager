//! Ícones próprios, somados aos que vêm com o `gpui-kit`.

use std::borrow::Cow;

use gpui_kit::{AssetSource, Result, SharedString, assets::AllAssets};

/// Janela com a faixa de abas no topo. A Segoe Fluent Icons só tem a faixa nos lados e embaixo.
pub const DOCK_TOP: &str = "app/dock-top.svg";

pub struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        match path {
            DOCK_TOP => Ok(Some(Cow::Borrowed(include_bytes!(
                "../../assets/dock-top.svg"
            )))),
            _ => AllAssets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        AllAssets.list(path)
    }
}
