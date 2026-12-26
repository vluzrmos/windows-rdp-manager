//! Dispositivos de áudio locais e controles de som das sessões RDP.

pub use ironrdp_rdpsnd_native::SessionAudioControl;
use ironrdp_rdpsnd_native::{AudioDeviceInfo, Direction, list_devices, set_preferred_device};

use crate::models::{AppSettings, AudioDevice};

/// Dispositivos de áudio ativos no Windows.
#[derive(Debug, Clone, Default)]
pub struct AudioDevices {
    pub outputs: Vec<AudioDeviceInfo>,
    pub inputs: Vec<AudioDeviceInfo>,
}

/// Consulta os dispositivos do Windows. Pode demorar: não chame na thread da interface.
pub fn list_audio_devices() -> AudioDevices {
    AudioDevices {
        outputs: list_devices(Direction::Output),
        inputs: list_devices(Direction::Input),
    }
}

/// Aplica os dispositivos escolhidos nas configurações, inclusive às sessões já abertas.
pub fn apply_audio_devices(settings: &AppSettings) {
    let id = |device: &Option<AudioDevice>| device.as_ref().map(|d| d.id.clone());
    set_preferred_device(Direction::Output, id(&settings.audio_output_device).as_deref());
    set_preferred_device(Direction::Input, id(&settings.audio_input_device).as_deref());
}
