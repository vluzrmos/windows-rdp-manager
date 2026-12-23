//! Lembra o tamanho da janela principal e das janelas destacadas entre execuções.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{App, Bounds, Context, Pixels, Subscription, Window, WindowBounds, px, size};

use crate::models::{WindowKey, WindowSize};
use crate::platform::window_control;
use crate::services::storage::StorageService;

pub const MAIN_MIN_SIZE: WindowSize = WindowSize::new(900, 600);
pub const MAIN_DEFAULT_SIZE: WindowSize = WindowSize::new(1200, 800);
pub const DETACHED_MIN_SIZE: WindowSize = WindowSize::new(640, 420);
pub const DETACHED_DEFAULT_SIZE: WindowSize = WindowSize::new(1200, 780);

/// Agrupa as gravações em disco enquanto o usuário arrasta a borda da janela.
const SAVE_DELAY: Duration = Duration::from_millis(500);

/// Área útil (sem a barra de tarefas) do monitor onde as janelas novas são abertas.
pub fn available_area(cx: &App) -> Option<(u32, u32)> {
    let area = cx.primary_display()?.visible_bounds().size;
    Some((f32::from(area.width) as u32, f32::from(area.height) as u32))
}

/// Tamanho com que a janela deve abrir: o último lembrado, ajustado ao monitor, ou o padrão.
pub fn opening_size(storage: &StorageService, key: &WindowKey, cx: &App) -> WindowSize {
    let (default, min) = match key {
        WindowKey::Main => (MAIN_DEFAULT_SIZE, MAIN_MIN_SIZE),
        WindowKey::Connection(_) => (DETACHED_DEFAULT_SIZE, DETACHED_MIN_SIZE),
    };
    match storage.window_size(key) {
        Some(saved) => saved.fit(min, available_area(cx)),
        None => default,
    }
}

pub fn to_gpui_size(value: WindowSize) -> gpui_kit::Size<Pixels> {
    size(px(value.width as f32), px(value.height as f32))
}

/// Limites iniciais da janela, centralizados no monitor principal.
pub fn opening_bounds(value: WindowSize, cx: &App) -> WindowBounds {
    let bounds = Bounds::centered(None, to_gpui_size(value), cx);
    if value.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

/// Tamanho atual, ou `None` quando ele não representa uma escolha do usuário: em tela cheia,
/// minimizada (o Windows deixa de informar que estava maximizada) ou oculta na bandeja.
fn current_size(window: &Window) -> Option<WindowSize> {
    if window_control::hwnd_from_window(window).is_some_and(|h| !window_control::is_window_presented(h)) {
        return None;
    }
    let (bounds, maximized) = match window.window_bounds() {
        WindowBounds::Fullscreen(_) => return None,
        WindowBounds::Maximized(bounds) => (bounds, true),
        WindowBounds::Windowed(bounds) => (bounds, false),
    };
    Some(WindowSize {
        width: f32::from(bounds.size.width).round() as u32,
        height: f32::from(bounds.size.height).round() as u32,
        maximized,
    })
}

/// Passa a lembrar o tamanho da janela a cada mudança. `opened` é o tamanho com que ela abriu:
/// só o que difere dele é gravado, para que um ajuste a um monitor menor não apague o preferido.
pub fn track_window_size<T: 'static>(
    storage: Arc<StorageService>,
    key: WindowKey,
    opened: WindowSize,
    window: &mut Window,
    cx: &mut Context<T>,
) -> Subscription {
    let mut last = opened;
    cx.observe_window_bounds(window, move |_, window, cx| {
        let Some(current) = current_size(window).filter(|size| *size != last) else {
            return;
        };
        last = current;
        if !storage.remember_window_size(&key, current) {
            return;
        }
        // Tarefa independente da janela: a gravação ocorre mesmo que ela feche antes do prazo.
        let storage = storage.clone();
        let executor = cx.background_executor().clone();
        cx.background_executor()
            .spawn(async move {
                executor.timer(SAVE_DELAY).await;
                let _ = storage.flush_window_sizes();
            })
            .detach();
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui_kit::{IntoElement, Render, TestAppContext, div};

    struct Tracked {
        _sub: Subscription,
    }

    impl Render for Tracked {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    #[gpui_kit::test]
    fn resizing_saves_only_the_final_size_of_that_window(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let storage = Arc::new(StorageService::with_dir(dir.path().to_path_buf()));
        let key = WindowKey::Connection("srv-1".into());

        let (tracked_storage, tracked_key) = (storage.clone(), key.clone());
        let (_view, cx) = cx.add_window_view(move |window, cx| Tracked {
            _sub: track_window_size(
                tracked_storage,
                tracked_key,
                DETACHED_DEFAULT_SIZE,
                window,
                cx,
            ),
        });

        cx.simulate_resize(size(px(1000.), px(700.)));
        cx.simulate_resize(size(px(1010.4), px(710.)));
        assert!(!dir.path().join("window_state.json").exists());

        cx.executor().advance_clock(SAVE_DELAY * 2);
        cx.run_until_parked();

        let reopened = StorageService::with_dir(dir.path().to_path_buf());
        assert_eq!(reopened.window_size(&key), Some(WindowSize::new(1010, 710)));
        assert_eq!(reopened.window_size(&WindowKey::Main), None);
    }
}
