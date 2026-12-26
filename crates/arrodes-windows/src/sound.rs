//! Records the microphone and what the machine plays, mixed into one stream. Each can be switched while it runs.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use arrodes_core::sound::mix;
use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WasapiError, WaveFormat};

/// Samples a second, for each of the two channels.
pub const RATE: u32 = 48_000;
pub const CHANNELS: u32 = 2;
/// How often the mixed sound goes out.
const TICK: Duration = Duration::from_millis(20);
/// How often a source that is switched off looks whether it is on again.
const REST: Duration = Duration::from_millis(100);
/// A source may run this far ahead of the clock before its oldest sound is dropped.
const MOST_AHEAD: usize = (RATE * CHANNELS / 4) as usize;

/// One source of sound: its switch, and what it has heard and nobody has taken yet.
struct Source {
    on: AtomicBool,
    heard: Mutex<VecDeque<u8>>,
}

impl Source {
    fn new(on: bool) -> Arc<Self> {
        Arc::new(Self { on: AtomicBool::new(on), heard: Mutex::default() })
    }

    /// At most `samples` samples from -1 to 1.
    fn take(&self, samples: usize) -> Vec<f32> {
        let mut heard = self.heard.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.on.load(Ordering::Relaxed) {
            heard.clear();
        }
        let extra = (heard.len() / 4).saturating_sub(samples + MOST_AHEAD);
        // whole pairs of samples, so left and right never change places
        heard.drain(..extra / 2 * 8);
        let ready = (heard.len() / 8 * 2).min(samples);
        let bytes: Vec<u8> = heard.drain(..ready * 4).collect();
        bytes.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
    }
}

/// The running sound recording; dropping it stops it.
pub struct Sound {
    microphone: Arc<Source>,
    system: Arc<Source>,
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl Sound {
    /// Passes 16-bit sound to `out` all the time: silence when nothing is heard or everything is switched off. A source
    /// that fails is reported to `problem` and stays silent.
    pub fn start(
        microphone: bool,
        system: bool,
        mut out: impl FnMut(&[u8]) + Send + 'static,
        problem: impl Fn(String) + Clone + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (microphone, system) = (Source::new(microphone), Source::new(system));
        let mut threads = Vec::new();
        for (source, direction, name) in [
            (microphone.clone(), Direction::Capture, "microphone"),
            (system.clone(), Direction::Render, "system sound"),
        ] {
            let (stop, problem) = (stop.clone(), problem.clone());
            threads.push(std::thread::spawn(move || {
                if let Err(error) = follow(&source, direction, &stop) {
                    problem(format!("{name}: {error}"));
                }
            }));
        }
        let (voice, machine, stopped) = (microphone.clone(), system.clone(), stop.clone());
        threads.push(std::thread::spawn(move || {
            let begin = Instant::now();
            let mut sent = 0_u64;
            while !stopped.load(Ordering::Relaxed) {
                std::thread::sleep(TICK);
                let elapsed = u64::try_from(begin.elapsed().as_millis()).unwrap_or(u64::MAX);
                let due = (elapsed * u64::from(RATE) / 1000).saturating_sub(sent);
                let samples = usize::try_from(due).unwrap_or_default() * CHANNELS as usize;
                out(&mix(&voice.take(samples), &machine.take(samples), samples));
                sent += due;
            }
        }));
        Self { microphone, system, stop, threads }
    }

    pub fn switch(&self, microphone: bool, system: bool) {
        self.microphone.on.store(microphone, Ordering::Relaxed);
        self.system.on.store(system, Ordering::Relaxed);
    }
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

/// Why the microphone cannot be heard, if so. It is only opened, not listened to.
pub fn microphone_problem() -> Option<String> {
    let _ = wasapi::initialize_mta();
    let open = || -> Result<(), WasapiError> {
        let device = DeviceEnumerator::new()?.get_default_device(Direction::Capture)?;
        let mut client = device.get_iaudioclient()?;
        let format = WaveFormat::new(32, 32, SampleType::Float, RATE as usize, CHANNELS as usize, None);
        let (period, _) = client.get_device_period()?;
        let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: period };
        client.initialize_client(&format, Direction::Capture, mode, None)
    };
    open().err().map(|error| error.to_string())
}

/// Listens whenever the source is on. The device is closed while it is off, so Windows shows no microphone in use.
fn follow(source: &Source, direction: Direction, stop: &AtomicBool) -> Result<(), WasapiError> {
    let _ = wasapi::initialize_mta();
    while !stop.load(Ordering::Relaxed) {
        if source.on.load(Ordering::Relaxed) {
            listen(source, direction, stop)?;
        } else {
            std::thread::sleep(REST);
        }
    }
    Ok(())
}

fn listen(source: &Source, direction: Direction, stop: &AtomicBool) -> Result<(), WasapiError> {
    let device = DeviceEnumerator::new()?.get_default_device(direction)?;
    let mut client = device.get_iaudioclient()?;
    let format = WaveFormat::new(32, 32, SampleType::Float, RATE as usize, CHANNELS as usize, None);
    let (period, _) = client.get_device_period()?;
    let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: period };
    client.initialize_client(&format, Direction::Capture, mode, None)?;
    let event = client.set_get_eventhandle()?;
    let reader = client.get_audiocaptureclient()?;
    client.start_stream()?;
    let mut new = VecDeque::new();
    while source.on.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed) {
        // a machine that plays nothing sends no event; that is silence, not a fault
        if event.wait_for_event(200).is_ok() {
            reader.read_from_device_to_deque(&mut new)?;
            source.heard.lock().unwrap_or_else(PoisonError::into_inner).append(&mut new);
        }
    }
    client.stop_stream()
}
