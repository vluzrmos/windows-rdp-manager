//! Áudio das sessões: configuração do cliente RDP e controles do crate em `vendor/ironrdp-rdpsnd-native`.

use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use ironrdp_client::config::Config;
use ironrdp_rdpeai::client::RdpeaiCaptureHandler as _;
use ironrdp_rdpeai::pdu::pcm_format;
use ironrdp_rdpsnd_native::capture::CaptureConfig;
use ironrdp_rdpsnd_native::{DeviceSelector, RdpeaiCaptureBackend};
use windows_rdp_manager::models::{AppSettings, AudioDevice, RdpConnection};
use windows_rdp_manager::services::audio::SessionAudioControl;
use windows_rdp_manager::services::ironrdp_session::build_ironrdp_config;

fn connection(audio_mode: u8) -> RdpConnection {
    serde_json::from_value(serde_json::json!({
        "id": "audio", "name": "Áudio", "host": "10.20.30.40", "username": "tester",
        "resources": { "audioMode": audio_mode },
    }))
    .unwrap()
}

fn config(conn: &RdpConnection, audio: &SessionAudioControl) -> Config {
    build_ironrdp_config(conn, "x", (1280, 720), audio, Arc::new(|_, _, _| false)).unwrap()
}

/// Sem RDPDR o Windows remoto mostra "Nenhum dispositivo de som", mesmo com o som redirecionado.
#[test]
fn sound_works_without_redirected_drives_or_printers() {
    let conn = connection(0);
    assert!(!conn.resources.redirect_drives && !conn.resources.redirect_printers);

    let audio = SessionAudioControl::new(false);
    let config = config(&conn, &audio);
    let channels = config.channels();
    assert!(channels.rdpdr.enabled);
    assert!(channels.sound);
    assert!(channels.audio_capture);
    assert_eq!(channels.audio.output_device, Some(audio.device_token()));
    assert_eq!(channels.audio.input_device, Some(audio.device_token()));
}

#[test]
fn audio_mode_distinguishes_remote_playback_from_no_sound() {
    let mode = |audio_mode| {
        let audio = SessionAudioControl::new(false);
        let config = config(&connection(audio_mode), &audio);
        format!("{:?}", config.connector().audio_playback_mode())
    };
    assert_eq!([mode(0), mode(1), mode(2)], ["Client", "Server", "Disabled"]);
}

#[test]
fn gain_follows_volume_and_mute() {
    let audio = SessionAudioControl::new(false);
    assert_eq!(audio.gain(), 0xFFFF);
    audio.set_volume(50);
    assert_eq!(audio.gain(), 0xFFFF / 4);
    audio.set_muted(true);
    assert_eq!((audio.gain(), audio.volume()), (0, 50));
    audio.set_muted(false);
    audio.set_volume(200);
    assert_eq!(audio.volume(), 100);
}

#[test]
fn device_token_resolves_only_while_the_session_lives() {
    let audio = SessionAudioControl::new(false);
    let token = audio.device_token();
    assert_eq!(DeviceSelector::parse(&token), DeviceSelector::Session(audio.clone()));
    drop(audio);
    assert!(!matches!(DeviceSelector::parse(&token), DeviceSelector::Session(_)));
}

/// Com o microfone desativado o servidor recebe silêncio em tempo real, sem depender de um microfone.
#[test]
fn disabled_microphone_sends_paced_silence() {
    let audio = SessionAudioControl::new(false);
    let mut backend = RdpeaiCaptureBackend::with_config(CaptureConfig {
        device: DeviceSelector::parse(&audio.device_token()),
    });
    let (tx, rx) = mpsc::channel();
    let format = pcm_format(1, 16_000, 16);
    // 20 ms por pacote.
    let status = backend.open(&format, &format, 640, Box::new(move |packet| drop(tx.send(packet))));
    assert_eq!(status, 0);

    let start = Instant::now();
    let mut packets = 0;
    while start.elapsed() < Duration::from_millis(500) {
        if let Ok(packet) = rx.recv_timeout(Duration::from_millis(200)) {
            assert_eq!(packet, vec![0; 640]);
            packets += 1;
        }
    }
    backend.close();
    assert!((10..=26).contains(&packets), "{packets} pacotes em 500 ms");
}

#[test]
fn audio_devices_default_to_the_windows_ones_and_round_trip() {
    let legacy: AppSettings = serde_json::from_str("{}").unwrap();
    assert_eq!((legacy.audio_output_device, legacy.audio_input_device), (None, None));

    let device = AudioDevice {
        id: "wasapi:{0.0.0.00000000}.{abc}".to_string(),
        name: "Alto-falantes (USB)".to_string(),
    };
    let settings = AppSettings {
        audio_output_device: Some(device.clone()),
        ..AppSettings::default()
    };
    let json = serde_json::to_string(&settings).unwrap();
    let saved: AppSettings = serde_json::from_str(&json).unwrap();
    assert_eq!((saved.audio_output_device, saved.audio_input_device), (Some(device), None));
}
