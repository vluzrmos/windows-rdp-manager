use std::collections::HashSet;
use std::mem::ManuallyDrop;

use anyhow::Result;
use windows::Win32::Foundation::S_FALSE;
use windows::Win32::Storage::EnhancedStorage::PKEY_Title;
use windows::Win32::System::Com::StructuredStorage::{PROPVARIANT, PropVariantClear};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::System::Variant::VT_BSTR;
use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW, ShellLink,
};
use windows::core::{BSTR, Interface, PCWSTR};

use crate::models::RdpConnection;
use crate::platform::window_control::APP_USER_MODEL_ID;

const CONNECT_ARG: &str = "--connect=";
const NEW_CONNECTION_ARG: &str = "--new-connection";
const MAX_RECENT: usize = 5;

struct ComGuard {
    should_uninit: bool,
}

impl ComGuard {
    fn init() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            should_uninit: hr.is_ok() || hr == S_FALSE,
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe { CoUninitialize() };
        }
    }
}

/// Atualiza a Jump List da barra de tarefas do Windows com Favoritos, Recentes e "Nova conexão".
pub fn update_jump_list(connections: &[RdpConnection]) -> Result<()> {
    let exe_path = std::env::current_exe()?;
    let exe_str = exe_path.to_string_lossy().into_owned();

    let _com = ComGuard::init();

    unsafe {
        let dest_list: ICustomDestinationList =
            CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER)?;

        let app_id_wide: Vec<u16> = APP_USER_MODEL_ID
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        dest_list.SetAppID(PCWSTR(app_id_wide.as_ptr()))?;

        let mut min_slots: u32 = 0;
        let removed_array: IObjectArray = dest_list.BeginList(&mut min_slots)?;
        let removed_args = collect_removed_args(&removed_array);

        // Favoritos em ordem alfabética (ignora conexões inativas)
        let mut favorites: Vec<&RdpConnection> = connections
            .iter()
            .filter(|c| !c.is_inactive && c.is_favorite)
            .collect();
        favorites.sort_by_key(|a| a.name.to_lowercase());

        // Recentes (não favoritos com lastConnectedAt), top 5
        let mut recents: Vec<&RdpConnection> = connections
            .iter()
            .filter(|c| !c.is_inactive && !c.is_favorite && c.last_connected_at.is_some())
            .collect();
        recents.sort_by(|a, b| {
            b.last_connected_at
                .unwrap_or(0)
                .cmp(&a.last_connected_at.unwrap_or(0))
        });
        recents.truncate(MAX_RECENT);

        for (category_name, list) in [("Favoritos", favorites), ("Recentes", recents)] {
            let collection: IObjectCollection =
                CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
            let mut count = 0usize;
            for conn in list {
                let args = format!("{CONNECT_ARG}{}", conn.id);
                if removed_args.contains(&args) {
                    continue;
                }
                let title = if conn.name.is_empty() {
                    conn.host.as_str()
                } else {
                    conn.name.as_str()
                };
                let desc = conn.address_with_port();
                let link = create_shell_link(&exe_str, &args, title, &desc)?;
                collection.AddObject(&link)?;
                count += 1;
            }
            if count > 0 {
                let cat_wide: Vec<u16> = category_name
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .collect();
                let obj_array: IObjectArray = collection.cast()?;
                dest_list.AppendCategory(PCWSTR(cat_wide.as_ptr()), &obj_array)?;
            }
        }

        // Tarefas fixas no fim da Jump List
        let tasks_collection: IObjectCollection =
            CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER)?;
        let new_conn_link = create_shell_link(
            &exe_str,
            NEW_CONNECTION_ARG,
            "Nova conexão",
            "Cadastrar uma nova conexão RDP",
        )?;
        tasks_collection.AddObject(&new_conn_link)?;
        let tasks_array: IObjectArray = tasks_collection.cast()?;
        dest_list.AddUserTasks(&tasks_array)?;

        dest_list.CommitList()?;
    }

    Ok(())
}

unsafe fn collect_removed_args(array: &IObjectArray) -> HashSet<String> {
    let mut removed = HashSet::new();
    let count = unsafe { array.GetCount().unwrap_or(0) };
    let mut buf = vec![0u16; 512];

    for i in 0..count {
        if let Ok(link) = unsafe { array.GetAt::<IShellLinkW>(i) } {
            buf.fill(0);
            if unsafe { link.GetArguments(&mut buf) }.is_ok() {
                let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
                let arg = String::from_utf16_lossy(&buf[..end]).trim().to_string();
                if !arg.is_empty() {
                    removed.insert(arg);
                }
            }
        }
    }
    removed
}

unsafe fn create_shell_link(
    exe_path: &str,
    args: &str,
    title: &str,
    description: &str,
) -> Result<IShellLinkW> {
    let link: IShellLinkW =
        unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)? };

    let exe_wide: Vec<u16> = exe_path.encode_utf16().chain(std::iter::once(0)).collect();
    let args_wide: Vec<u16> = args.encode_utf16().chain(std::iter::once(0)).collect();
    let desc_wide: Vec<u16> = description.encode_utf16().chain(std::iter::once(0)).collect();

    unsafe {
        link.SetPath(PCWSTR(exe_wide.as_ptr()))?;
        link.SetArguments(PCWSTR(args_wide.as_ptr()))?;
        link.SetDescription(PCWSTR(desc_wide.as_ptr()))?;
        link.SetIconLocation(PCWSTR(exe_wide.as_ptr()), 0)?;

        let prop_store: IPropertyStore = link.cast()?;
        let mut pv = PROPVARIANT::default();
        {
            let inner = &mut *pv.Anonymous.Anonymous;
            inner.vt = VT_BSTR;
            inner.Anonymous.bstrVal = ManuallyDrop::new(BSTR::from(title));
        }
        let set_res = prop_store.SetValue(&PKEY_Title, &pv);
        let _ = PropVariantClear(&mut pv);
        set_res?;
        prop_store.Commit()?;
    }

    Ok(link)
}

#[allow(dead_code)]
fn _unused_co_task_mem_free() {
    unsafe { CoTaskMemFree(None) };
}
