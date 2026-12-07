//! Diálogo "Salvar como" nativo via `IFileSaveDialog` (Common Item Dialog).
//!
//! Usado no lugar do `rfd` para salvar arquivos porque o `rfd` não permite
//! configurar as flags do diálogo. Por padrão o Windows cria um arquivo de
//! teste no destino antes de confirmar o "Salvar"; em pastas sincronizadas
//! na nuvem (OneDrive com Arquivos Sob Demanda, etc.) essa criação falha e o
//! diálogo exibe "Arquivo não encontrado. Verifique o nome do arquivo e tente
//! novamente.". Com `FOS_NOTESTFILECREATE` o teste é pulado e a gravação real
//! (feita pelo app depois) funciona normalmente.

use std::path::PathBuf;

use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{
    FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_NOTESTFILECREATE,
    FOS_OVERWRITEPROMPT, FOS_PATHMUSTEXIST, FileSaveDialog, IFileSaveDialog, SIGDN_FILESYSPATH,
};
use windows::core::{HSTRING, PCWSTR};

/// Opções do diálogo de salvar.
#[derive(Debug, Clone)]
pub struct SaveDialogOptions {
    /// HWND da janela dona do diálogo (modal sobre ela).
    pub parent: Option<isize>,
    pub title: Option<String>,
    pub file_name: String,
    pub filter_name: String,
    /// Extensão sem ponto (ex.: `"rdpbackup"`).
    pub extension: String,
}

/// Abre o diálogo "Salvar como" numa thread STA dedicada e devolve o caminho
/// escolhido (ou `None` se o usuário cancelar / ocorrer erro).
///
/// Rodar em thread própria evita abrir um message loop Win32 aninhado na
/// thread da UI do GPUI (o que causa panic por borrow reentrante).
pub async fn save_file(opts: SaveDialogOptions) -> Option<PathBuf> {
    let (tx, rx) = async_channel::bounded(1);
    std::thread::Builder::new()
        .name("save-file-dialog".into())
        .spawn(move || {
            let _ = tx.send_blocking(show_save_dialog(&opts));
        })
        .ok()?;
    rx.recv().await.ok().flatten()
}

fn show_save_dialog(opts: &SaveDialogOptions) -> Option<PathBuf> {
    unsafe {
        let com_ok = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_ok();
        let result = run_dialog(opts);
        if com_ok {
            CoUninitialize();
        }
        match result {
            Ok(path) => path,
            Err(e) => {
                eprintln!("[file_dialog] erro no diálogo de salvar: {e:?}");
                None
            }
        }
    }
}

unsafe fn run_dialog(opts: &SaveDialogOptions) -> windows::core::Result<Option<PathBuf>> {
    unsafe {
        let dialog: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;

        // Mesmas flags do yasct-screen-capture-tool (NOCHANGEDIR, sem *MUSTEXIST)
        // + FOS_NOTESTFILECREATE, que é o que de fato evita o erro no OneDrive.
        let mut flags = dialog.GetOptions()?
            | FOS_OVERWRITEPROMPT
            | FOS_NOCHANGEDIR
            | FOS_FORCEFILESYSTEM
            | FOS_NOTESTFILECREATE;
        flags.0 &= !(FOS_FILEMUSTEXIST.0 | FOS_PATHMUSTEXIST.0);
        dialog.SetOptions(flags)?;
        if let Some(title) = &opts.title {
            dialog.SetTitle(&HSTRING::from(title.as_str()))?;
        }

        let filter_name = HSTRING::from(opts.filter_name.as_str());
        let filter_spec = HSTRING::from(format!("*.{}", opts.extension));
        let all_name = HSTRING::from("Todos os arquivos");
        let all_spec = HSTRING::from("*.*");
        let specs = [
            COMDLG_FILTERSPEC {
                pszName: PCWSTR(filter_name.as_ptr()),
                pszSpec: PCWSTR(filter_spec.as_ptr()),
            },
            COMDLG_FILTERSPEC {
                pszName: PCWSTR(all_name.as_ptr()),
                pszSpec: PCWSTR(all_spec.as_ptr()),
            },
        ];
        dialog.SetFileTypes(&specs)?;
        dialog.SetFileTypeIndex(1)?;
        dialog.SetDefaultExtension(&HSTRING::from(opts.extension.as_str()))?;
        dialog.SetFileName(&HSTRING::from(opts.file_name.as_str()))?;

        let parent = opts.parent.map(|h| HWND(h as *mut _));
        if dialog.Show(parent).is_err() {
            // Cancelado pelo usuário (HRESULT_FROM_WIN32(ERROR_CANCELLED)) ou falha.
            return Ok(None);
        }

        let item = dialog.GetResult()?;
        let raw = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = raw.to_string();
        CoTaskMemFree(Some(raw.0 as *const _));
        Ok(path.ok().map(PathBuf::from))
    }
}
