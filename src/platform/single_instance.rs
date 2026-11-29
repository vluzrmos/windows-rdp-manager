use std::io::{Read, Write};
use std::os::windows::io::FromRawHandle;

use serde::{Deserialize, Serialize};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, ERROR_PIPE_CONNECTED, GetLastError, HANDLE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_WRITE, FILE_SHARE_NONE, OPEN_EXISTING,
    PIPE_ACCESS_INBOUND,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::core::w;

use crate::platform::{AppEvent, NavigateTarget};

const MUTEX_NAME: windows::core::PCWSTR =
    w!(r"Local\br.com.vluzrmos.windowsrdpmanager.single_instance");
const PIPE_NAME: windows::core::PCWSTR =
    w!(r"\\.\pipe\br.com.vluzrmos.windowsrdpmanager.ipc");

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CliArgs {
    pub hidden: bool,
    pub connect_id: Option<String>,
    pub new_connection: bool,
}

impl CliArgs {
    pub fn from_env() -> Self {
        Self::parse_args(std::env::args().skip(1))
    }

    pub fn parse_args<I, S>(args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut parsed = Self::default();
        for arg in args {
            let s = arg.as_ref();
            if s == "--hidden" {
                parsed.hidden = true;
            } else if s == "--new-connection" {
                parsed.new_connection = true;
            } else if let Some(id) = s.strip_prefix("--connect=") {
                let id = id.trim();
                if !id.is_empty() {
                    parsed.connect_id = Some(id.to_string());
                }
            }
        }
        parsed
    }
}

pub struct SingleInstanceGuard {
    mutex: HANDLE,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.mutex.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.mutex);
            }
        }
    }
}

/// Garante instância única do aplicativo.
/// Se já houver instância ativa, envia os argumentos CLI pelo Named Pipe e retorna `None`.
pub fn try_acquire_or_forward(
    cli: &CliArgs,
    tx: async_channel::Sender<AppEvent>,
) -> Option<SingleInstanceGuard> {
    let mutex = unsafe { CreateMutexW(None, false, MUTEX_NAME) }.ok()?;
    let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;

    if already_exists {
        let _ = send_to_primary_instance(cli);
        unsafe {
            let _ = CloseHandle(mutex);
        }
        return None;
    }

    std::thread::spawn(move || {
        run_pipe_server(tx);
    });

    Some(SingleInstanceGuard { mutex })
}

fn send_to_primary_instance(cli: &CliArgs) -> std::io::Result<()> {
    let payload = serde_json::to_vec(cli).unwrap_or_default();
    for _ in 0..10 {
        let handle = unsafe {
            CreateFileW(
                PIPE_NAME,
                FILE_GENERIC_WRITE.0,
                FILE_SHARE_NONE,
                None,
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                None,
            )
        };
        if let Ok(h) = handle
            && !h.is_invalid()
        {
            let mut file = unsafe { std::fs::File::from_raw_handle(h.0) };
            file.write_all(&payload)?;
            file.flush()?;
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    Ok(())
}

fn run_pipe_server(tx: async_channel::Sender<AppEvent>) {
    loop {
        let pipe = unsafe {
            CreateNamedPipeW(
                PIPE_NAME,
                PIPE_ACCESS_INBOUND,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                PIPE_UNLIMITED_INSTANCES,
                0,
                4096,
                0,
                None,
            )
        };
        if pipe.is_invalid() {
            std::thread::sleep(std::time::Duration::from_millis(250));
            continue;
        }

        let connected = match unsafe { ConnectNamedPipe(pipe, None) } {
            Ok(()) => true,
            Err(err) => err.code() == ERROR_PIPE_CONNECTED.into(),
        };
        if connected {
            let mut file = unsafe { std::fs::File::from_raw_handle(pipe.0) };
            let mut buf = Vec::new();
            let _ = file.read_to_end(&mut buf);
            // Fecha pipe após DisconnectNamedPipe? File::drop fecha o handle.
            // Vamos desconectar antes de dropar.
            let _ = unsafe { DisconnectNamedPipe(pipe) };
            drop(file);

            let args = serde_json::from_slice::<CliArgs>(&buf).unwrap_or_default();
            let event = if let Some(id) = args.connect_id {
                AppEvent::ConnectById(id)
            } else if args.new_connection {
                AppEvent::Navigate(NavigateTarget::NewConnection)
            } else {
                AppEvent::ShowMainWindow
            };
            let _ = tx.send_blocking(event);
        } else {
            unsafe {
                let _ = CloseHandle(pipe);
            }
        }
    }
}
