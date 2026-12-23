use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// Tamanho lembrado de uma janela, em pixels lógicos (independente do DPI do monitor).
///
/// Com `maximized`, `width`/`height` guardam o tamanho para o qual a janela volta ao restaurar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowSize {
    pub width: u32,
    pub height: u32,
    #[serde(default)]
    pub maximized: bool,
}

impl WindowSize {
    pub const fn new(width: u32, height: u32) -> Self {
        Self { width, height, maximized: false }
    }

    /// Ajusta o tamanho para caber em `available` sem ficar menor que `min`.
    /// O mínimo prevalece quando o monitor é menor que ele.
    pub fn fit(self, min: WindowSize, available: Option<(u32, u32)>) -> Self {
        let (max_w, max_h) = available.unwrap_or((u32::MAX, u32::MAX));
        Self {
            width: self.width.min(max_w).max(min.width),
            height: self.height.min(max_h).max(min.height),
            maximized: self.maximized,
        }
    }
}

/// Identifica de qual janela é o tamanho lembrado.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowKey {
    Main,
    /// Janela destacada da conexão com este id.
    Connection(String),
}

/// Tamanhos persistidos em `window_state.json`.
///
/// Ficam fora de `settings.json` e `connections.json` porque mudam a cada redimensionamento e
/// só fazem sentido nesta máquina (não entram no backup exportado).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WindowSizes {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub main: Option<WindowSize>,
    #[serde(default)]
    pub connections: HashMap<String, WindowSize>,
}
