//! Records the microphone and what the machine plays, mixed into one stream.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use arrodes_core::sound::mix;
use wasapi::{DeviceEnumerator, Direction, SampleType, StreamMode, WaveFormat};

use crate::Error;

/// Samples a second, for each of the two channels.
pub const RATE: u32 = 48_000;
pub const CHANNELS: u32 = 2;
/// How often the mixed sound goes out.
const TICK: Duration = Duration::from_millis(20);
/// A source may run this far ahead of the clock before its oldest sound is dropped.
const MOST_AHEAD: usize = (RATE * CHANNELS / 4) as usize;

type Queue = Arc<Mutex<VecDeque<u8>>>;

/// The running sound recording.
pub struct Sound {
    stop: Arc<AtomicBool>,
    threads: Vec<JoinHandle<()>>,
}

impl Sound {
    /// Starts the sources asked for and passes 16-bit sound to `out`. A source that fails is reported to `problem` and
    /// stays silent; the recording goes on.
    pub fn start(
        microphone: bool,
        system: bool,
        mut out: impl FnMut(&[u8]) + Send + 'static,
        problem: impl Fn(String) + Clone + Send + 'static,
    ) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let mut threads = Vec::new();
        let mut source = |wanted: bool, direction: Direction, name: &'static str| {
            let queue = Queue::default();
            if wanted {
                let (queue, stop, problem) = (queue.clone(), stop.clone(), problem.clone());
                threads.push(std::thread::spawn(move || {
                    if let Err(error) = listen(direction, &queue, &stop) {
                        problem(format!("{name}: {error}"));
                    }
                }));
            }
            queue
        };
        let voice = source(microphone, Direction::Capture, "microphone");
        let machine = source(system, Direction::Render, "system sound");
        let stopped = stop.clone();
        threads.push(std::thread::spawn(move || {
            let begin = Instant::now();
            let mut sent = 0_u64;
            while !stopped.load(Ordering::Relaxed) {
                std::thread::sleep(TICK);
                let due = begin.elapsed().as_millis() as u64 * u64::from(RATE) / 1000 - sent;
                let samples = usize::try_from(due).unwrap_or_default() * CHANNELS as usize;
                out(&mix(&take(&voice, samples), &take(&machine, samples), samples));
                sent += due;
            }
        }));
        Self { stop, threads }
    }

    pub fn stop(self) {
        self.stop.store(true, Ordering::Relaxed);
        for thread in self.threads {
            let _ = thread.join();
        }
    }
}

fn take(queue: &Queue, samples: usize) -> Vec<f32> {
    let mut queue = queue.lock().unwrap_or_else(PoisonError::into_inner);
    let extra = (queue.len() / 4).saturating_sub(samples + MOST_AHEAD);
    queue.drain(..extra / 2 * 8);
    let ready = (queue.len() / 8 * 2).min(samples);
    let bytes: Vec<u8> = queue.drain(..ready * 4).collect();
    bytes.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect()
}

fn listen(direction: Direction, queue: &Queue, stop: &AtomicBool) -> Result<(), Error> {
    wasapi::initialize_mta().ok()?;
    let device = DeviceEnumerator::new()?.get_default_device(direction)?;
    let mut client = device.get_iaudioclient()?;
    let format = WaveFormat::new(32, 32, SampleType::Float, RATE as usize, CHANNELS as usize, None);
    let (period, _) = client.get_device_period()?;
    let mode = StreamMode::EventsShared { autoconvert: true, buffer_duration_hns: period };
    client.initialize_client(&format, Direction::Capture, mode, None)?;
    let event = client.set_get_eventhandle()?;
    let reader = client.get_audiocaptureclient()?;
    client.start_stream()?;
    let mut heard = VecDeque::new();
    while !stop.load(Ordering::Relaxed) {
        // a machine that plays nothing sends no event; that is silence, not a fault
        if event.wait_for_event(200).is_ok() {
            reader.read_from_device_to_deque(&mut heard)?;
            queue.lock().unwrap_or_else(PoisonError::into_inner).append(&mut heard);
        }
    }
    client.stop_stream()?;
    Ok(())
}
