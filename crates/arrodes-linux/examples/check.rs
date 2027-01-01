//! Tries the adapters on a real desktop, without the interface: the monitors, a picture, a recording of five seconds,
//! its copy as a GIF and the saved last moments. The desktop asks for the screen on the way.
//!
//! `cargo run -p arrodes-linux --example check`

#[cfg(target_os = "linux")]
const ALL: arrodes_core::port::Extras = arrodes_core::port::Extras {
    microphone: true,
    system_sound: true,
    keys: true,
    clicks: false,
    webcam: true,
    halo: false,
    pointer: true,
};

#[cfg(target_os = "linux")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::time::Duration;

    use arrodes_core::area::Area;
    use arrodes_core::camera::{Face, FaceLook};
    use arrodes_core::export::{Cut, ExportPlan, Format, Quality};
    use arrodes_core::port::RecordPlan;
    use arrodes_core::project::Project;
    use arrodes_core::settings::{Appearance, KeysLook, KeysPlace};

    // `replay` as the argument tries only the saving of the last moments
    let only_replay = std::env::args().any(|argument| argument == "replay");
    let system = arrodes_linux::system();
    for camera in system.cameras.all() {
        println!("{camera:?}: {:?}", system.cameras.modes(&camera.id));
    }
    let camera = system.cameras.open(None, None);
    std::thread::sleep(Duration::from_secs(2));
    println!("camera: {:?}; {:?}", camera.state(), camera.controls());
    let out = std::env::temp_dir().join("arrodes-check");
    let monitors = system.screen.monitors();
    println!("monitors: {monitors:?}");
    let monitor = *monitors.first().ok_or("no monitor")?;

    // GNOME lets only an app whose window has the focus ask for this the first time
    match system.screen.capture(monitor.area) {
        Ok(shot) => {
            println!("picture: {:?}", system.files.save_picture(&shot.picture, &out.join("picture.png")));
            println!("clipboard: {:?}", system.clipboard.put_picture(&shot.picture));
        }
        Err(error) => println!("picture: {error}"),
    }
    println!("microphone: {:?}", system.microphone.problem(None));

    let extras = ALL;
    let plan = RecordPlan {
        monitor,
        area: monitor.area,
        app: None,
        path: out.join("video.mp4"),
        fps: 30,
        video_bps: 8_000_000,
        extras,
        keys_place: KeysPlace::default(),
        keys_look: KeysLook::default(),
        own_keys: Vec::new(),
        microphone: None,
        theme: String::new(),
        appearance: Appearance::default(),
        language: arrodes_core::settings::Language::default(),
    };
    if only_replay {
        let mut replay = system.recorder.keep(plan, Duration::from_secs(10))?;
        std::thread::sleep(Duration::from_secs(12));
        println!("replay: {:?}", replay.save(Duration::from_secs(10), &out.join("replay.mp4")));
        return Ok(());
    }
    let mut take = system.recorder.start(plan.clone())?;
    let place = Area { left: 20, top: 20, width: 240, height: 240 };
    take.show_face(Some(Face { camera: camera.clone(), place, look: FaceLook::default() }));
    take.mark();
    std::thread::sleep(Duration::from_secs(2));
    take.pause(true);
    std::thread::sleep(Duration::from_secs(1));
    take.pause(false);
    std::thread::sleep(Duration::from_secs(3));
    println!("health: {:?}", take.health());
    let report = take.finish()?;
    println!("video: {report:?}; {:?}", system.films.open(&report.path)?);

    let cut = Cut { from: Duration::from_secs(1), to: Duration::from_secs(3) };
    for (format, name) in [(Format::Gif, "cut.gif"), (Format::Mp4, "cut.mp4")] {
        let plan = ExportPlan { cut, format, quality: Quality::by_hand((1280, 720), 24, true) };
        println!("{name}: {:?}", system.films.export(&report.path, &plan, &out.join(name)));
    }

    let folder = out.join("to-edit");
    let mut take = system.recorder.start_to_edit(RecordPlan { path: folder.clone(), ..plan.clone() })?;
    take.show_face(Some(Face { camera, place, look: FaceLook::default() }));
    std::thread::sleep(Duration::from_secs(3));
    take.mark();
    println!("to edit: {:?}", take.finish()?);

    println!("microphones: {:?}", system.microphone.all());
    let project: Project = serde_json::from_str(&system.library.read_text(&Project::file(&folder))?)?;
    let second = Duration::from_secs(1);
    println!(
        "edited picture: {:?}",
        system.films.edited_picture(&folder, &project, second, 360).map(|p| (p.width(), p.height()))
    );
    println!("loudness: {:?}", system.films.loudness(&folder.join(arrodes_core::project::MICROPHONE), 8));
    drop(system.films.play(&folder, &project, Duration::ZERO));
    let quality = Quality { max_height: 720, fps: 30, video_bps: 4_000_000, audio_bps: 128_000 };
    for (format, name) in [(Format::Mp4, "edited.mp4"), (Format::Gif, "edited.gif")] {
        let cut = Cut { from: Duration::ZERO, to: Duration::from_secs(60) };
        let export = ExportPlan { format, quality, cut };
        println!("{name}: {:?}", system.films.export_edited(&folder, &project, &export, &out.join(name), &|_| true));
    }

    let mut replay = system.recorder.keep(plan, Duration::from_secs(10))?;
    std::thread::sleep(Duration::from_secs(12));
    println!("replay: {:?}", replay.save(Duration::from_secs(10), &out.join("replay.mp4")));
    println!("files in {}", out.display());
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn main() {}
