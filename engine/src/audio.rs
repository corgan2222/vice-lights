//! Listens to what the computer plays (the default output's loopback), only while it is wanted. Nothing is
//! recorded or kept: each short piece of sound is turned into a few numbers and dropped.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use vice_lights_core::sound::{Levels, WINDOW};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;

use crate::lock;

/// Work that is only done while it is wanted, and ends at once when asked to.
#[derive(Default)]
pub struct Switch {
    state: Mutex<(bool, bool)>, // wanted, stopped
    changed: Condvar,
}

impl Switch {
    pub fn set(&self, on: bool) {
        let mut state = lock(&self.state);
        if state.0 != on {
            state.0 = on;
            self.changed.notify_all();
        }
    }
    pub fn stop(&self) {
        lock(&self.state).1 = true;
        self.changed.notify_all();
    }
    pub fn stopped(&self) -> bool {
        lock(&self.state).1
    }
    fn wanted(&self) -> bool {
        let state = lock(&self.state);
        state.0 && !state.1
    }
    /// Waits a moment for work. False when there is none yet.
    pub fn wait(&self) -> bool {
        let state = lock(&self.state);
        let (state, _) = self.changed.wait_timeout_while(state, Duration::from_millis(500), |s| !s.0 && !s.1).unwrap_or_else(|e| e.into_inner());
        state.0 && !state.1
    }
    /// Sleeps, unless it is stopped.
    pub fn rest(&self, time: Duration) {
        let state = lock(&self.state);
        drop(self.changed.wait_timeout_while(state, time, |s| !s.1));
    }
}

#[derive(Default)]
struct Shared {
    switch: Switch,
    calm: AtomicBool,
    levels: Mutex<Levels>,
    problem: Mutex<String>,
}

pub struct Listener {
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    /// `clock` is what `Levels` counts its seconds from.
    pub fn start(clock: Instant) -> Self {
        let shared = Arc::new(Shared::default());
        let s = shared.clone();
        let thread = std::thread::spawn(move || {
            let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
            while !s.switch.stopped() {
                if !s.switch.wait() {
                    continue;
                }
                match Loopback::open() {
                    Ok(source) => {
                        lock(&s.problem).clear();
                        let end = listen(&source, &s, clock);
                        *lock(&s.levels) = Levels::default();
                        if let Err(why) = end {
                            *lock(&s.problem) = why; // the device was unplugged or changed
                            s.switch.rest(Duration::from_secs(2));
                        }
                    }
                    Err(why) => {
                        *lock(&s.problem) = why;
                        s.switch.rest(Duration::from_secs(30)); // an output device may be plugged in later
                    }
                }
            }
            unsafe { CoUninitialize() };
        });
        Self { shared, thread: Some(thread) }
    }

    pub fn want(&self, on: bool, calm: bool) {
        self.shared.calm.store(calm, Ordering::Relaxed);
        self.shared.switch.set(on);
    }

    pub fn levels(&self) -> Levels {
        lock(&self.shared.levels).clone()
    }

    pub fn problem(&self) -> String {
        lock(&self.shared.problem).clone()
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.shared.switch.stop();
        let _ = self.thread.take().map(JoinHandle::join);
    }
}

fn listen(source: &Loopback, s: &Shared, clock: Instant) -> Result<(), String> {
    let (mut left, mut right) = (vec![], vec![]);
    let every = (source.rate / 44100).max(1) as usize; // a studio device at 192 kHz: every fourth sample is enough
    while s.switch.wanted() {
        let some = source.read(every, &mut left, &mut right)?;
        let now = clock.elapsed().as_secs_f64();
        if left.len() >= WINDOW {
            let (l, r) = (&left[left.len() - WINDOW..], &right[right.len() - WINDOW..]);
            lock(&s.levels).feed(l, r, f64::from(source.rate) / every as f64, now, s.calm.load(Ordering::Relaxed));
            left.clear();
            right.clear();
        } else if !some {
            lock(&s.levels).quiet(now);
            s.switch.rest(Duration::from_millis(20));
        }
    }
    Ok(())
}

struct Loopback {
    client: IAudioClient,
    capture: IAudioCaptureClient,
    channels: usize,
    rate: u32,
}

impl Loopback {
    fn open() -> Result<Self, String> {
        let none = |e: windows::core::Error| format!("No sound output to listen to ({}).", e.message());
        unsafe {
            let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).map_err(none)?;
            let device = devices.GetDefaultAudioEndpoint(eRender, eConsole).map_err(none)?;
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None).map_err(none)?;
            let format = client.GetMixFormat().map_err(none)?;
            let WAVEFORMATEX { nChannels: channels, nSamplesPerSec: rate, wBitsPerSample: bits, .. } = *format;
            let ready = if bits == 32 && channels > 0 {
                // shared, loopback, 200 ms
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 2_000_000, 0, format, None).map_err(none)
            } else {
                Err("The sound device mixes in a format this mod does not read.".into())
            };
            CoTaskMemFree(Some(format.cast()));
            ready?;
            let capture = client.GetService().map_err(none)?;
            client.Start().map_err(none)?;
            Ok(Self { client, capture, channels: channels.into(), rate })
        }
    }

    /// Adds the next piece of sound. False when nothing is being played.
    fn read(&self, every: usize, left: &mut Vec<f64>, right: &mut Vec<f64>) -> Result<bool, String> {
        let gone = |e: windows::core::Error| format!("The sound device is gone ({}).", e.message());
        unsafe {
            if self.capture.GetNextPacketSize().map_err(gone)? == 0 {
                return Ok(false);
            }
            let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
            self.capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None).map_err(gone)?;
            let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null();
            if !silent {
                let samples = std::slice::from_raw_parts(data.cast::<f32>(), frames as usize * self.channels);
                for frame in samples.chunks_exact(self.channels).step_by(every) {
                    left.push(frame[0].into());
                    right.push(frame[usize::from(self.channels > 1)].into());
                }
            }
            self.capture.ReleaseBuffer(frames).map_err(gone)?;
            Ok(!silent && frames > 0)
        }
    }
}

impl Drop for Loopback {
    fn drop(&mut self) {
        let _ = unsafe { self.client.Stop() };
    }
}
