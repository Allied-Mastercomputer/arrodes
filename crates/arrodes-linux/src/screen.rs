//! The monitors and pictures of the desktop.
//!
//! Desktop pixels are those of the picture the portal takes of the whole desktop: the logical layout of the compositor
//! times the largest scale of a monitor. Wayland tells no program where the pointer or the windows of others are.

use arrodes_core::area::Area;
use arrodes_core::bitmap::Bitmap;
use arrodes_core::port::{Files, Monitor, PortError, PortResult, Program, Screen, Seen, Shot};
use wayland_client::globals::{registry_queue_init, GlobalListContents};
use wayland_client::protocol::{wl_output, wl_registry};
use wayland_client::{Connection, Dispatch, QueueHandle};
use wayland_protocols::xdg::xdg_output::zv1::client::{zxdg_output_manager_v1, zxdg_output_v1};

pub struct Desktop;

/// What the compositor says of one output.
#[derive(Debug, Default, Clone, Copy)]
struct Output {
    name: u32,
    place: (i32, i32),
    logical: (i32, i32),
    mode: (i32, i32),
}

#[derive(Default)]
struct Outputs(Vec<Output>);

impl Outputs {
    fn of(&mut self, name: u32) -> Option<&mut Output> {
        self.0.iter_mut().find(|output| output.name == name)
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Outputs {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_output::WlOutput, u32> for Outputs {
    fn event(
        all: &mut Self,
        _: &wl_output::WlOutput,
        event: wl_output::Event,
        name: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(output) = all.of(*name) else { return };
        if let wl_output::Event::Mode { width, height, flags, .. } = event {
            if flags.into_result().is_ok_and(|flags| flags.contains(wl_output::Mode::Current)) {
                output.mode = (width, height);
            }
        }
    }
}

impl Dispatch<zxdg_output_manager_v1::ZxdgOutputManagerV1, ()> for Outputs {
    fn event(
        _: &mut Self,
        _: &zxdg_output_manager_v1::ZxdgOutputManagerV1,
        _: zxdg_output_manager_v1::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<zxdg_output_v1::ZxdgOutputV1, u32> for Outputs {
    fn event(
        all: &mut Self,
        _: &zxdg_output_v1::ZxdgOutputV1,
        event: zxdg_output_v1::Event,
        name: &u32,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let Some(output) = all.of(*name) else { return };
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, y } => output.place = (x, y),
            zxdg_output_v1::Event::LogicalSize { width, height } => output.logical = (width, height),
            _ => {}
        }
    }
}

fn outputs() -> Option<Vec<Output>> {
    let connection = crate::compositor()?;
    let (globals, mut queue) = registry_queue_init::<Outputs>(&connection).ok()?;
    let handle = queue.handle();
    let manager: zxdg_output_manager_v1::ZxdgOutputManagerV1 = globals.bind(&handle, 1..=3, ()).ok()?;
    let mut all = Outputs::default();
    let listed = globals.contents().clone_list();
    for global in listed.iter().filter(|global| global.interface == "wl_output") {
        let name = global.name;
        let output: wl_output::WlOutput = globals.registry().bind(name, global.version.min(4), &handle, name);
        manager.get_xdg_output(&output, &handle, name);
        all.0.push(Output { name, ..Output::default() });
    }
    queue.roundtrip(&mut all).ok()?;
    Some(all.0)
}

/// The monitors in desktop pixels, from left to right; the one at the origin is the primary one.
#[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation, clippy::cast_sign_loss, reason = "pixels")]
fn monitors_of(outputs: &[Output]) -> Vec<Monitor> {
    let ratio = |o: &Output| {
        // a turned monitor has the sides of its mode the other way round
        let long = if (o.logical.0 > o.logical.1) == (o.mode.0 > o.mode.1) { o.mode.0 } else { o.mode.1 };
        long as f32 / o.logical.0.max(1) as f32
    };
    let largest = outputs.iter().map(ratio).fold(1.0, f32::max);
    let left = outputs.iter().map(|o| o.place.0).min().unwrap_or(0);
    let top = outputs.iter().map(|o| o.place.1).min().unwrap_or(0);
    let pixels = |logical: i32| (logical as f32 * largest).round() as i32;
    let mut monitors: Vec<Monitor> = outputs
        .iter()
        .map(|o| Monitor {
            id: u64::from(o.name),
            area: Area {
                left: pixels(o.place.0 - left),
                top: pixels(o.place.1 - top),
                width: pixels(o.logical.0).unsigned_abs(),
                height: pixels(o.logical.1).unsigned_abs(),
            },
            scale: ratio(o),
            primary: o.place == (left, top),
        })
        .collect();
    monitors.sort_by_key(|monitor| (monitor.area.left, monitor.area.top));
    monitors
}

/// The monitor at a place of the layout of the compositor, where a screen cast says it stands.
pub fn monitor_at(place: (i32, i32)) -> Option<Monitor> {
    let all = outputs()?;
    let name = all.iter().find(|output| output.place == place)?.name;
    monitors_of(&all).into_iter().find(|monitor| monitor.id == u64::from(name))
}

impl Screen for Desktop {
    fn monitors(&self) -> Vec<Monitor> {
        monitors_of(&outputs().unwrap_or_default())
    }

    fn windows(&self) -> Vec<Area> {
        Vec::new()
    }

    fn programs(&self) -> Vec<Program> {
        Vec::new()
    }

    fn capture(&self, area: Area) -> PortResult<Shot> {
        let path = crate::portal::screenshot()?;
        let whole = crate::files::Desktop.load_picture(&path);
        // the portal leaves its file behind
        let _ = std::fs::remove_file(&path);
        let picture = whole?.crop(area).ok_or(PortError::EmptyArea)?;
        Ok(Shot { area, picture, pointer: None })
    }

    fn pointer(&self) -> (i32, i32) {
        let monitors = self.monitors();
        let primary = monitors.iter().find(|monitor| monitor.primary).or(monitors.first());
        primary.map_or((0, 0), |monitor| {
            let area = monitor.area;
            (area.left + (area.width / 2).cast_signed(), area.top + (area.height / 2).cast_signed())
        })
    }

    fn front_title(&self) -> Option<String> {
        None
    }

    /// The desktop shows no program the pictures of its monitors or windows without asking the person each time.
    fn preview(&self, _: Seen, _: (u32, u32)) -> Option<Bitmap> {
        None
    }
}
