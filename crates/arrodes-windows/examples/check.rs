//! Tries on a real Windows what the tests can only pretend: it records while somebody types, twice in a row, keeps the last
//! moments, reads the videos back and uses the clipboard and the shell. With the path of the app as an argument it also starts
//! the app and records with its hotkeys. It ends with an error when anything went wrong; a crash ends it as well.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    windows_check::run()
}

#[cfg(windows)]
#[allow(unsafe_code, reason = "keys and clicks are sent the way another program would send them")]
mod windows_check {
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command, ExitCode};
    use std::time::{Duration, Instant};

    use arrodes_core::area::Area;
    use arrodes_core::export::{Choice, Format};
    use arrodes_core::port::{Extras, Monitor, RecordPlan, System};
    use arrodes_core::settings::{Appearance, KeysLook, KeysPlace};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
        KEYEVENTF_UNICODE, MOUSEEVENTF_ABSOLUTE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MOVE,
        MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY, VK_2, VK_A, VK_BACK, VK_CONTROL, VK_RETURN, VK_S, VK_SHIFT,
        VK_SPACE,
    };

    type Outcome = Result<String, String>;

    /// Runs one part and says how it went.
    fn part(name: &str, failed: &mut u32, work: impl FnOnce() -> Outcome) {
        println!(".... {name}");
        tracing::info!("check: {name}");
        let begun = Instant::now();
        match work() {
            Ok(said) => println!("ok   {name}: {said} ({:.1} s)", begun.elapsed().as_secs_f32()),
            Err(why) => {
                *failed += 1;
                println!("FAIL {name}: {why}");
            }
        }
    }

    pub fn run() -> ExitCode {
        let folder = std::env::temp_dir().join("arrodes-check");
        let _ = std::fs::remove_dir_all(&folder);
        if let Err(error) = std::fs::create_dir_all(&folder) {
            println!("no folder for the check: {error}");
            return ExitCode::FAILURE;
        }
        arrodes_common::log::start(&folder.join("logs"), env!("CARGO_PKG_VERSION"));
        arrodes_windows::stand_firm();
        let system = arrodes_windows::system();
        let monitor = system.screen.monitors()[0];
        println!("{}, {monitor:?}", arrodes_windows::machine());
        let mut failed = 0;
        part("a picture of the screen, saved and copied", &mut failed, || picture(&system, monitor, &folder));
        part("letters of every kind", &mut failed, || letters(&system));
        let videos = [folder.join("first.mp4"), folder.join("second.mp4")];
        for (video, area) in videos.iter().zip([Area { width: 640, height: 480, ..monitor.area }, monitor.area]) {
            part("a recording while somebody types", &mut failed, || recording(&system, monitor, area, video));
            part("the video can be read", &mut failed, || read(&system, video));
        }
        part("a GIF and a smaller video", &mut failed, || export(&system, &videos[0]));
        part("the last moments, saved twice", &mut failed, || moments(&system, monitor, &folder));
        part("the folder of a video, and the video", &mut failed, || shell(&system, &videos[0]));
        if let Some(app) = std::env::args().nth(1) {
            part("the app records with its hotkeys", &mut failed, || app_records(Path::new(&app)));
        }
        print_logs(&folder.join("logs"));
        println!("{failed} failed");
        ExitCode::from(u8::from(failed > 0))
    }

    fn text(error: impl std::fmt::Display) -> String {
        error.to_string()
    }

    fn picture(system: &System, monitor: Monitor, folder: &Path) -> Outcome {
        let shot = system.screen.capture(monitor.area).map_err(text)?;
        let path = folder.join("picture.png");
        system.files.save_picture(&shot.picture, &path).map_err(text)?;
        system.clipboard.put_picture(&shot.picture).map_err(text)?;
        system.clipboard.put_files(std::slice::from_ref(&path)).map_err(text)?;
        let again = system.files.load_picture(&path).map_err(text)?;
        Ok(format!("{} x {}", again.width(), again.height()))
    }

    fn letters(system: &System) -> Outcome {
        for text in ["A", "Ctrl + S", "ế", "Space", "漢字", "🙂", "", " "] {
            let writing = system.writer.write(text, 22.0);
            let empty = writing.letters.elements().is_empty() && writing.pictures.is_empty();
            if empty != text.trim().is_empty() {
                return Err(format!("“{text}” gives {}", if empty { "nothing" } else { "a shape" }));
            }
        }
        Ok("all drawn".to_owned())
    }

    fn plan(monitor: Monitor, area: Area, path: &Path) -> RecordPlan {
        let extras = Extras {
            microphone: true,
            system_sound: true,
            keys: true,
            clicks: true,
            webcam: false,
            halo: false,
            pointer: true,
        };
        RecordPlan {
            app: None,
            monitor,
            area,
            path: path.to_owned(),
            fps: 30,
            video_bps: 8_000_000,
            extras,
            keys_place: KeysPlace::Center,
            keys_look: KeysLook::Filled,
            own_keys: Vec::new(),
            microphone: None,
            theme: String::new(),
            appearance: Appearance::Dark,
            language: arrodes_core::settings::Language::default(),
        }
    }

    fn recording(system: &System, monitor: Monitor, area: Area, path: &Path) -> Outcome {
        let mut take = system.recorder.start(plan(monitor, area, path)).map_err(text)?;
        types_for(Duration::from_secs(8));
        take.pause(true);
        types_for(Duration::from_secs(1));
        take.pause(false);
        types_for(Duration::from_secs(2));
        if take.has_ended() {
            println!("     it ended by itself");
        }
        let report = take.finish().map_err(text)?;
        let seconds = report.length.as_secs_f32();
        if !(8.0..=13.0).contains(&seconds) {
            return Err(format!("it is {seconds:.1} s long; {:?}", report.problems));
        }
        Ok(format!("{seconds:.1} s, {:?}", report.problems))
    }

    fn read(system: &System, path: &Path) -> Outcome {
        let film = system.films.open(path).map_err(text)?;
        let moments = [Duration::ZERO, film.length / 2];
        let pictures = system.films.pictures(path, &moments, 200).map_err(text)?;
        if pictures.len() != 2 || film.length < Duration::from_secs(8) {
            return Err(format!("{film:?}, {} pictures", pictures.len()));
        }
        Ok(format!("{film:?}"))
    }

    fn export(system: &System, from: &Path) -> Outcome {
        let film = system.films.open(from).map_err(text)?;
        let mut said = Vec::new();
        for format in [Format::Mp4, Format::Gif] {
            let mut choice = Choice::new(film.length, (film.width, film.height), 20_000_000, true, 15);
            choice.format = format;
            let plan = choice.plan().ok_or("there is no plan")?;
            let to = from.with_file_name(format!("exported.{}", format.extension()));
            system.films.export(from, &plan, &to).map_err(text)?;
            said.push(format!("{} {} KB", format.extension(), std::fs::metadata(&to).map_err(text)?.len() / 1024));
        }
        Ok(said.join(", "))
    }

    fn moments(system: &System, monitor: Monitor, folder: &Path) -> Outcome {
        let mut replay =
            system.recorder.keep(plan(monitor, monitor.area, folder), Duration::from_secs(15)).map_err(text)?;
        let mut said = Vec::new();
        for (i, wait) in [12, 6].into_iter().enumerate() {
            types_for(Duration::from_secs(wait));
            let path = folder.join(format!("moments-{i}.mp4"));
            let report = replay.save(Duration::from_secs(15), &path).map_err(text)?;
            let film = system.films.open(&path).map_err(text)?;
            said.push(format!(
                "{:.1} s said, {:.1} s in the file",
                report.length.as_secs_f32(),
                film.length.as_secs_f32()
            ));
        }
        Ok(said.join("; "))
    }

    fn shell(system: &System, path: &Path) -> Outcome {
        system.files.reveal(path).map_err(text)?;
        system.files.show(path.parent().ok_or("no folder")?).map_err(text)?;
        // a server has no program for videos; what counts is that the app survives the question
        let shown = system.files.show(path).map_err(text);
        std::thread::sleep(Duration::from_secs(5));
        Ok(format!("video: {shown:?}"))
    }

    fn print_logs(folder: &Path) {
        for log in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|file| file.path()) {
            println!("---- {}\n{}", log.display(), std::fs::read_to_string(&log).unwrap_or_default());
        }
    }

    fn app_records(app: &Path) -> Outcome {
        let mut child = Command::new(app).spawn().map_err(text)?;
        let said = drive(&mut child);
        let alive = child.try_wait().map_err(text)?;
        let _ = child.kill();
        print_logs(&arrodes_windows::logs());
        match alive {
            Some(status) => Err(format!("the app is gone: {status}, after {said:?}")),
            None => said,
        }
    }

    fn drive(child: &mut Child) -> Outcome {
        let mut wait = |seconds, what: &str| {
            std::thread::sleep(Duration::from_secs(seconds));
            child.try_wait().map_err(text)?.map_or(Ok(()), |status| Err(format!("gone after {what}: {status}")))
        };
        wait(8, "the start")?;
        chord(&[VK_CONTROL, VK_SHIFT, VK_2]);
        wait(3, "asking for a video")?;
        drag((12_000, 12_000), (45_000, 45_000));
        wait(3, "drawing the region")?;
        chord(&[VK_CONTROL, VK_SHIFT, VK_2]);
        wait(4, "starting the recording")?;
        types_for(Duration::from_secs(8));
        wait(1, "typing")?;
        chord(&[VK_CONTROL, VK_SHIFT, VK_2]);
        wait(10, "stopping")?;
        let videos = std::env::var_os("USERPROFILE").map_or_default(PathBuf::from).join("Videos").join("Arrodes");
        let files = std::fs::read_dir(&videos).map_err(|e| format!("{}: {e}", videos.display()))?;
        let names: Vec<String> = files.flatten().map(|file| file.file_name().to_string_lossy().into_owned()).collect();
        let is_video = |name: &str| Path::new(name).extension().is_some_and(|kind| kind.eq_ignore_ascii_case("mp4"));
        if names.iter().any(|name| is_video(name) && !name.starts_with('.')) {
            Ok(format!("{names:?}"))
        } else {
            Err(format!("no video in {}: {names:?}", videos.display()))
        }
    }

    // ---- a person at the keyboard ----

    fn send(input: INPUT) {
        // SAFETY: the list holds one input of the size that is passed.
        unsafe { SendInput(&[input], i32::try_from(size_of::<INPUT>()).unwrap_or_default()) };
    }

    fn key(key: VIRTUAL_KEY, scan: u16, flags: KEYBD_EVENT_FLAGS) {
        let ki = KEYBDINPUT { wVk: key, wScan: scan, dwFlags: flags, ..Default::default() };
        send(INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki } });
    }

    fn mouse(place: (i32, i32), flags: MOUSE_EVENT_FLAGS) {
        let mi = MOUSEINPUT { dx: place.0, dy: place.1, dwFlags: flags | MOUSEEVENTF_ABSOLUTE, ..Default::default() };
        send(INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi } });
        std::thread::sleep(Duration::from_millis(30));
    }

    fn chord(keys: &[VIRTUAL_KEY]) {
        for one in keys {
            key(*one, 0, KEYBD_EVENT_FLAGS(0));
        }
        std::thread::sleep(Duration::from_millis(60));
        for one in keys.iter().rev() {
            key(*one, 0, KEYEVENTF_KEYUP);
        }
    }

    /// In parts of 65536 of the monitor.
    fn drag(from: (i32, i32), to: (i32, i32)) {
        mouse(from, MOUSEEVENTF_MOVE);
        mouse(from, MOUSEEVENTF_LEFTDOWN);
        for step in 1..=10 {
            let between = |a: i32, b: i32| a + (b - a) * step / 10;
            mouse((between(from.0, to.0), between(from.1, to.1)), MOUSEEVENTF_MOVE);
        }
        mouse(to, MOUSEEVENTF_LEFTUP);
    }

    /// Types like a person with a program for Vietnamese: plain keys, then keys taken back and letters sent in their place.
    fn types_for(time: Duration) {
        let begun = Instant::now();
        while begun.elapsed() < time {
            for one in [VK_A, VK_S, VK_BACK, VK_BACK, VK_SPACE, VK_RETURN] {
                chord(&[one]);
            }
            for letter in "tiếng Việt 🙂".encode_utf16() {
                key(VIRTUAL_KEY(0), letter, KEYEVENTF_UNICODE);
                key(VIRTUAL_KEY(0), letter, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP);
                std::thread::sleep(Duration::from_millis(15));
            }
            chord(&[VK_CONTROL, VK_S]);
            mouse((9_000, 60_000), MOUSEEVENTF_MOVE);
        }
    }
}
