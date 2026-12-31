//! Records the microphone and what the machine plays, mixed into one stream. Each can be switched while it runs.

use std::cell::Cell;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use arrodes_core::port::{Loudness, Microphone};
use arrodes_core::sound::Flow;
use wasapi::{AudioClient, Device, DeviceEnumerator, Direction, SampleType, StreamMode, WasapiError, WaveFormat};
use windows::core::w;
use windows::Win32::System::Threading::AvSetMmThreadCharacteristicsW;

/// Samples a second, for each of the two channels.
pub const RATE: u32 = 48_000;
pub const CHANNELS: u32 = 2;
/// How often the mixed sound goes out.
const TICK: Duration = Duration::from_millis(20);
/// When no time was given to this program for so long, the machine was asleep.
pub const ASLEEP: Duration = Duration::from_secs(5);
/// How often a source that is switched off looks whether it is on again.
const REST: Duration = Duration::from_millis(100);
/// Sound that is held back, so that a late piece leaves no hole: 40 ms.
const READY: usize = (RATE * CHANNELS / 25) as usize;
/// How often it looks for a device again after the old one was unplugged: every ten rests.
const AGAIN: u32 = 10;
/// How often it is asked whether Windows uses another device by now. The old one stays open and would be silent.
const DEVICE: Duration = Duration::from_secs(2);
/// A source may run this far ahead of the clock before its oldest sound is dropped.
const MOST_AHEAD: usize = (RATE * CHANNELS / 4) as usize;

/// Where sound comes from.
#[derive(Debug, Clone)]
enum Origin {
    /// The one with this name in the system, else the one the system uses.
    Device(Direction, Option<String>),
    /// What one process plays.
    Process(u32),
}

/// The microphone that is wanted. It can be changed while it is listened to.
#[derive(Default)]
struct Wish {
    id: Mutex<Option<String>>,
    changed: AtomicBool,
}

/// One source of sound: its switch, and what it has heard and nobody has taken yet.
struct Source {
    on: AtomicBool,
    /// It is on, and cannot be listened to now.
    lost: AtomicBool,
    heard: Mutex<Flow>,
}

impl Source {
    fn new(on: bool) -> Arc<Self> {
        Arc::new(Self {
            on: AtomicBool::new(on),
            lost: AtomicBool::new(false),
            heard: Mutex::new(Flow::new(READY, MOST_AHEAD)),
        })
    }

    /// At most `samples` samples from -1 to 1.
    fn take(&self, samples: usize) -> Vec<f32> {
        let mut heard = self.heard.lock().unwrap_or_else(PoisonError::into_inner);
        if !self.on.load(Ordering::Relaxed) {
            heard.clear();
        }
        heard.take(samples)
    }
}

/// The running sound recording; dropping it stops it.
pub struct Sound {
    microphone: Arc<Source>,
    system: Arc<Source>,
    wish: Arc<Wish>,
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl Sound {
    /// With `app`, only what that process plays is taken of the system sound. Passes the microphone, the system sound and how many
    /// samples are due to `out` all the time; a source that is silent or switched off passes none. One that fails is reported to
    /// `problem` and stays silent.
    pub fn start(
        (microphone, chosen): (bool, Option<String>),
        system: bool,
        app: Option<u32>,
        mut out: impl FnMut(&[f32], &[f32], usize) + Send + 'static,
        problem: impl Fn(String) + Clone + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let (microphone, system) = (Source::new(microphone), Source::new(system));
        let mut threads = Vec::new();
        let wish = Arc::new(Wish { id: Mutex::new(chosen.clone()), ..Wish::default() });
        let machine = app.map_or(Origin::Device(Direction::Render, None), Origin::Process);
        for (source, from, name) in [
            (microphone.clone(), Origin::Device(Direction::Capture, chosen), "microphone"),
            (system.clone(), machine, "system sound"),
        ] {
            let (stop, problem, wish) = (stop.clone(), problem.clone(), wish.clone());
            threads.push(std::thread::spawn(move || {
                follow(&source, from, &wish, &stop, |error| problem(format!("{name}: {error}")));
            }));
        }
        let (voice, machine, stopped) = (microphone.clone(), system.clone(), stop.clone());
        threads.push(std::thread::spawn(move || {
            prefer_sound();
            let begin = Instant::now();
            let mut sent = 0_u64;
            while !stopped.load(Ordering::Relaxed) {
                std::thread::sleep(TICK);
                let elapsed = u64::try_from(begin.elapsed().as_millis()).unwrap_or(u64::MAX);
                let due = (elapsed * u64::from(RATE) / 1000).saturating_sub(sent);
                if due > u64::from(RATE) * ASLEEP.as_secs() {
                    // silence for the whole night would fill the memory; the recording leaves this time out
                    sent += due;
                    continue;
                }
                let samples = usize::try_from(due).unwrap_or_default() * CHANNELS as usize;
                out(&voice.take(samples), &machine.take(samples), samples);
                sent += due;
            }
        }));
        Self { microphone, system, wish, stop, threads }
    }

    /// Whether the microphone is wanted and gives nothing.
    pub fn voice_lost(&self) -> bool {
        self.microphone.on.load(Ordering::Relaxed) && self.microphone.lost.load(Ordering::Relaxed)
    }

    /// Goes on with another microphone, after a gap of a moment.
    pub fn change_microphone(&self, id: Option<String>) {
        *self.wish.id.lock().unwrap_or_else(PoisonError::into_inner) = id;
        self.wish.changed.store(true, Ordering::Relaxed);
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

/// The microphone Windows uses.
pub struct DefaultMicrophone;

impl Microphone for DefaultMicrophone {
    fn problem(&self, id: Option<&str>) -> Option<String> {
        problem(id)
    }

    fn all(&self) -> Vec<(String, String)> {
        let _ = wasapi::initialize_mta();
        let all = || -> Result<Vec<(String, String)>, WasapiError> {
            let devices = DeviceEnumerator::new()?.get_device_collection(Direction::Capture)?;
            (0..devices.get_nbr_devices()?)
                .map(|i| {
                    devices.get_device_at_index(i).and_then(|device| Ok((device.get_id()?, device.get_friendlyname()?)))
                })
                .collect()
        };
        all().unwrap_or_default()
    }

    fn listen(&self, id: Option<&str>) -> Option<Box<dyn Loudness>> {
        let (source, stop) = (Source::new(true), Arc::new(AtomicBool::new(false)));
        let from = Origin::Device(Direction::Capture, id.map(str::to_owned));
        let (heard, ended) = (source.clone(), stop.clone());
        // one that cannot be opened stays silent, and why is told elsewhere
        std::thread::spawn(move || follow(&heard, from, &Wish::default(), &ended, |_| {}));
        Some(Box::new(Listening { source, stop }))
    }
}

/// A microphone that is only listened to. Dropping it closes the microphone.
struct Listening {
    source: Arc<Source>,
    stop: Arc<AtomicBool>,
}

impl Loudness for Listening {
    fn now(&self) -> f32 {
        self.source.take(READY).into_iter().map(f32::abs).fold(0.0, f32::max).min(1.0)
    }
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The wanted device, else the one Windows uses, and whether it is the wanted one. One that was unplugged is no reason for silence.
fn device(direction: Direction, id: Option<&str>) -> Result<(Device, bool), WasapiError> {
    let devices = DeviceEnumerator::new()?;
    if let Some(device) =
        id.and_then(|id| devices.get_device(id).ok()).filter(|device| device.get_iaudioclient().is_ok())
    {
        return Ok((device, true));
    }
    Ok((devices.get_default_device(direction)?, false))
}

/// Why the microphone cannot be heard, if so. It is only opened, not listened to.
fn problem(id: Option<&str>) -> Option<String> {
    let _ = wasapi::initialize_mta();
    let open = || -> Result<(), WasapiError> {
        let device = device(Direction::Capture, id)?.0;
        let mut client = device.get_iaudioclient()?;
        let format = WaveFormat::new(32, 32, SampleType::Float, RATE as usize, CHANNELS as usize, None);
        let (period, _) = client.get_device_period()?;
        let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: period };
        client.initialize_client(&format, Direction::Capture, mode, None)
    };
    open().err().map(|error| error.to_string())
}

/// Listens whenever the source is on. The device is closed while it is off, so Windows shows no microphone in use. When the
/// device goes, as when a headset is unplugged, the one Windows uses then is taken.
fn follow(source: &Source, mut from: Origin, wish: &Wish, stop: &AtomicBool, problem: impl Fn(WasapiError)) {
    let _ = wasapi::initialize_mta();
    prefer_sound();
    let heard = Cell::new(false);
    while !stop.load(Ordering::Relaxed) {
        if let Origin::Device(Direction::Capture, id) = &mut from {
            if wish.changed.swap(false, Ordering::Relaxed) {
                id.clone_from(&wish.id.lock().unwrap_or_else(PoisonError::into_inner));
            }
        }
        if !source.on.load(Ordering::Relaxed) {
            std::thread::sleep(REST);
        } else if let Err(error) = listen(source, &from, wish, stop, &heard) {
            source.lost.store(true, Ordering::Relaxed);
            tracing::warn!("the sound broke off: {error}");
            // one that was heard until now has gone, as with the screen it belongs to: that is told when no other takes its place
            if !heard.replace(false) {
                problem(error);
            }
            for _ in 0..AGAIN {
                if !stop.load(Ordering::Relaxed) {
                    std::thread::sleep(REST);
                }
            }
        }
    }
}

/// Lets Windows run this thread in time for sound, also while the encoder uses the whole machine.
fn prefer_sound() {
    let mut task = 0;
    // SAFETY: the text and the number are alive for the call. The wish ends with the thread.
    let _ = unsafe { AvSetMmThreadCharacteristicsW(w!("Audio"), &raw mut task) };
}

fn listen(
    source: &Source,
    from: &Origin,
    wish: &Wish,
    stop: &AtomicBool,
    heard: &Cell<bool>,
) -> Result<(), WasapiError> {
    let (mut client, period, device) = match from {
        Origin::Device(direction, id) => {
            let (device, wanted) = device(*direction, id.as_deref())?;
            let client = device.get_iaudioclient()?;
            let (period, _) = client.get_device_period()?;
            // the wanted one stays, whatever Windows uses
            (client, period, (!wanted).then_some((*direction, device.get_id()?)))
        }
        // with the processes it has started; such a client has no device that could be asked for its period
        Origin::Process(process) => (AudioClient::new_application_loopback_client(*process, true)?, 0, None),
    };
    let format = WaveFormat::new(32, 32, SampleType::Float, RATE as usize, CHANNELS as usize, None);
    let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: period };
    client.initialize_client(&format, Direction::Capture, mode, None)?;
    let event = client.set_get_eventhandle()?;
    let reader = client.get_audiocaptureclient()?;
    client.start_stream()?;
    heard.set(true);
    source.lost.store(false, Ordering::Relaxed);
    let (mut new, mut asked) = (VecDeque::new(), Instant::now());
    let voice = matches!(from, Origin::Device(Direction::Capture, _));
    let other = || voice && wish.changed.load(Ordering::Relaxed);
    while !other() && source.on.load(Ordering::Relaxed) && !stop.load(Ordering::Relaxed) {
        // a machine that plays nothing sends no event; that is silence, not a fault
        if event.wait_for_event(200).is_ok() {
            reader.read_from_device_to_deque(&mut new)?;
            source.heard.lock().unwrap_or_else(PoisonError::into_inner).hear(&mut new);
        }
        if asked.elapsed() >= DEVICE {
            asked = Instant::now();
            if device.as_ref().is_some_and(|(direction, id)| used_now(*direction).is_some_and(|now| now != *id)) {
                tracing::info!("Windows uses another sound device, and so does the recording");
                break;
            }
        }
    }
    client.stop_stream()
}

/// The device Windows uses now, if there is one.
fn used_now(direction: Direction) -> Option<String> {
    DeviceEnumerator::new().ok()?.get_default_device(direction).ok()?.get_id().ok()
}
