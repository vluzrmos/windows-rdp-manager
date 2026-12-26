//! Live audio controls for one RDP session, and the application-wide preferred devices.
//!
//! Not part of upstream IronRDP. `ironrdp-client` builds the audio backends itself and only lets the
//! embedder name a device, so a [`SessionAudioControl`] travels in that name as a
//! [token](SessionAudioControl::device_token) that [`DeviceSelector::parse`] resolves back.

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use crate::device::{DeviceSelector, Direction};

const TOKEN_PREFIX: &str = "rdp-session-audio:";

/// Highest value accepted by [`SessionAudioControl::set_volume`].
pub const MAX_VOLUME: u8 = 100;

static NEXT_ID: AtomicU64 = AtomicU64::new(1);
static SESSIONS: Mutex<Option<HashMap<u64, Weak<Inner>>>> = Mutex::new(None);
static PREFERRED_OUTPUT: Mutex<DeviceSelector> = Mutex::new(DeviceSelector::Default);
static PREFERRED_INPUT: Mutex<DeviceSelector> = Mutex::new(DeviceSelector::Default);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn preferred(direction: Direction) -> &'static Mutex<DeviceSelector> {
    match direction {
        Direction::Output => &PREFERRED_OUTPUT,
        Direction::Input => &PREFERRED_INPUT,
    }
}

/// Selects the device every session uses for `direction`; `None` follows the system default.
///
/// Open streams move to the new device by themselves.
pub fn set_preferred_device(direction: Direction, device: Option<&str>) {
    let selector = match device.map(DeviceSelector::parse) {
        // A session token is not a device, and would make the lookup recurse.
        None | Some(DeviceSelector::Session(_)) => DeviceSelector::Default,
        Some(selector) => selector,
    };
    *lock(preferred(direction)) = selector;
}

pub(crate) fn preferred_device(direction: Direction) -> DeviceSelector {
    lock(preferred(direction)).clone()
}

struct Inner {
    id: u64,
    muted: AtomicBool,
    volume: AtomicU8,
    microphone: AtomicBool,
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(sessions) = lock(&SESSIONS).as_mut() {
            sessions.remove(&self.id);
        }
    }
}

/// Mute, volume and microphone switches of one session. Clones share the same state.
#[derive(Clone)]
pub struct SessionAudioControl(Arc<Inner>);

impl SessionAudioControl {
    /// Creates a control at full volume, with the microphone on or off.
    pub fn new(microphone_enabled: bool) -> Self {
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let inner = Arc::new(Inner {
            id,
            muted: AtomicBool::new(false),
            volume: AtomicU8::new(MAX_VOLUME),
            microphone: AtomicBool::new(microphone_enabled),
        });
        lock(&SESSIONS)
            .get_or_insert_with(HashMap::new)
            .insert(id, Arc::downgrade(&inner));
        Self(inner)
    }

    /// Device name that makes a backend obey this control. Valid while the control is alive.
    pub fn device_token(&self) -> String {
        format!("{TOKEN_PREFIX}{}", self.0.id)
    }

    pub(crate) fn from_token(value: &str) -> Option<Self> {
        let id: u64 = value.strip_prefix(TOKEN_PREFIX)?.parse().ok()?;
        lock(&SESSIONS).as_ref()?.get(&id)?.upgrade().map(Self)
    }

    pub fn is_muted(&self) -> bool {
        self.0.muted.load(Ordering::Relaxed)
    }

    pub fn set_muted(&self, muted: bool) {
        self.0.muted.store(muted, Ordering::Relaxed);
    }

    /// Volume from 0 to [`MAX_VOLUME`], kept while muted.
    pub fn volume(&self) -> u8 {
        self.0.volume.load(Ordering::Relaxed)
    }

    pub fn set_volume(&self, volume: u8) {
        self.0.volume.store(volume.min(MAX_VOLUME), Ordering::Relaxed);
    }

    pub fn is_microphone_enabled(&self) -> bool {
        self.0.microphone.load(Ordering::Relaxed)
    }

    pub fn set_microphone_enabled(&self, enabled: bool) {
        self.0.microphone.store(enabled, Ordering::Relaxed);
    }

    /// Sample gain, where 0xFFFF is unity. Squared so that the slider feels even to the ear.
    pub fn gain(&self) -> u16 {
        if self.is_muted() {
            return 0;
        }
        let volume = u32::from(self.volume());
        let max = u32::from(MAX_VOLUME);
        u16::try_from(volume * volume * 0xFFFF / (max * max)).unwrap_or(u16::MAX)
    }
}

impl core::fmt::Debug for SessionAudioControl {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("SessionAudioControl")
            .field("id", &self.0.id)
            .field("muted", &self.is_muted())
            .field("volume", &self.volume())
            .field("microphone", &self.is_microphone_enabled())
            .finish()
    }
}

impl PartialEq for SessionAudioControl {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for SessionAudioControl {}
