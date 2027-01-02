//! Smoke-test drag source and drop target, driven by a virtual pointer.
//! Send: `dnd_client [--move] [--mime <type>] [--hold <ms>] [--via <x> <y>]... <x> <y> <uri>...`
//! drags URIs from its own layer surface to an output position, through the `--via` points in
//! order, and holds `--hold` ms there before the release; with `--move` the source offers only
//! `move`, else `copy,move`.
//! Exit: 0 after `dnd_finished`, 1 after `cancelled`, 2 on a setup error.
//! Receive: `dnd_client --receive [--move] [--hold <ms>] <x> <y>` drags from an output position to
//! its own surface, sets `move` (with `--move`) or `copy` as its action, holds `--hold` ms there
//! before the release and reads `text/uri-list`. Exit: 0 after the read, 1 on a failed drag or read, 2 on a setup error.
//! Click: `dnd_client --click <x> <y> <gap_ms>` clicks twice at an output position, `gap_ms` apart.
//! Exit: 0 after the clicks, 2 on a setup error.
//! Band: `dnd_client --band <hold_ms> <x0> <y0> <x1> <y1> [<x> <y>]...` presses at the first point,
//! moves to each further point, holds `hold_ms` and releases. Exit: 0 after the release, 2 on a
//! setup error.
//! Keys: `dnd_client --keys <step>...` types through a virtual keyboard with a fixed `us` keymap.
//! Steps: `up`, `down`, `left`, `right`, `enter`, `escape`, `f2`, `home`, `backspace`, `delete`,
//! `ctrl+<a-z|left|right|backspace>`, `alt+<left|right|backspace>`, `ctrl+shift+<a-z|left|right>`, `ctrl+click:<x>:<y>`, `click:<x>:<y>`, `rclick:<x>:<y>` (right click),
//! `move:<x>:<y>` (motion only), `wait:<ms>` (a pause that keeps the virtual devices) and `type:<text>` (chars `a`–`z`, `0`–`9` and `.`). Exit:
//! 0 after the steps, 2 on a setup error.

use std::{
    error::Error,
    fs::File,
    io::{Read, Write},
    os::fd::AsFd,
    process::ExitCode,
    thread::sleep,
    time::{Duration, Instant},
};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    data_device_manager::{
        DataDeviceManagerState, WritePipe,
        data_device::{DataDevice, DataDeviceData, DataDeviceHandler},
        data_offer::{DataOfferHandler, DragOffer},
        data_source::{DataSourceHandler, DragSource},
    },
    delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::{
        client::{
            Connection, Dispatch, Proxy, QueueHandle, delegate_noop,
            globals::registry_queue_init,
            protocol::{
                wl_buffer::WlBuffer,
                wl_callback::{self, WlCallback},
                wl_data_device::WlDataDevice,
                wl_data_device_manager::DndAction,
                wl_data_source::WlDataSource,
                wl_output,
                wl_pointer::{ButtonState, WlPointer},
                wl_seat::WlSeat,
                wl_surface::WlSurface,
            },
        },
        protocols::wp::{
            single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1,
            viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
        },
        protocols_misc::zwp_virtual_keyboard_v1::client::{
            zwp_virtual_keyboard_manager_v1::ZwpVirtualKeyboardManagerV1,
            zwp_virtual_keyboard_v1::ZwpVirtualKeyboardV1,
        },
        protocols_wlr::virtual_pointer::v1::client::{
            zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1,
            zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
        },
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
};

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
// evdev key codes (linux/input-event-codes.h).
const KEY_ESC: u32 = 1;
const KEY_BACKSPACE: u32 = 14;
const KEY_ENTER: u32 = 28;
const KEY_LEFTCTRL: u32 = 29;
const KEY_LEFTSHIFT: u32 = 42;
const KEY_LEFTALT: u32 = 56;
const KEY_F2: u32 = 60;
const KEY_HOME: u32 = 102;
const KEY_UP: u32 = 103;
const KEY_DOT: u32 = 52;
const KEY_LEFT: u32 = 105;
const KEY_RIGHT: u32 = 106;
const KEY_DOWN: u32 = 108;
const KEY_DELETE: u32 = 111;
const SIZE: u32 = 64;
const URI_LIST: &str = "text/uri-list";
/// Motions to the client surface before a drag `enter` is given up.
const ENTER_TRIES: u32 = 100;
const GLOBALS: [&str; 7] = [
    "wl_compositor",
    "zwlr_layer_shell_v1",
    "wl_seat",
    "wl_data_device_manager",
    "wp_single_pixel_buffer_manager_v1",
    "wp_viewporter",
    "zwlr_virtual_pointer_manager_v1",
];

fn main() -> Result<ExitCode, Box<dyn Error>> {
    let Some((mode, mimes, target, uris, points, steps)) =
        parse_args(std::env::args().skip(1).collect())
    else {
        eprintln!(
            "usage: dnd_client [--move] [--mime <type>] [--hold <ms>] [--via <x> <y>]... <x> <y> <uri>..."
        );
        eprintln!("       dnd_client --receive [--move] [--hold <ms>] <x> <y>");
        eprintln!("       dnd_client --click <x> <y> <gap_ms>");
        eprintln!("       dnd_client --band <hold_ms> <x0> <y0> <x1> <y1> [<x> <y>]...");
        eprintln!(
            "       dnd_client --keys <up|down|left|right|enter|escape|f2|home|backspace|delete|"
        );
        eprintln!(
            "                          ctrl+<a-z|left|right|backspace>|alt+<left|right|backspace>|ctrl+shift+<a-z|left|right>|ctrl+click:<x>:<y>|click:<x>:<y>|rclick:<x>:<y>|"
        );
        eprintln!("                          move:<x>:<y>|wait:<ms>|type:<[a-z0-9.]+>>...");
        return Ok(ExitCode::from(2));
    };

    let conn = Connection::connect_to_env()?;
    let (globals, mut event_queue) = registry_queue_init::<Client>(&conn)?;
    let qh = event_queue.handle();

    let present = globals.contents().clone_list();
    if let Some(missing) = GLOBALS
        .iter()
        .find(|name| !present.iter().any(|g| g.interface == **name))
    {
        eprintln!("client: missing {missing}");
        return Ok(ExitCode::from(2));
    }

    let compositor = CompositorState::bind(&globals, &qh)?;
    let layer_shell = LayerShell::bind(&globals, &qh)?;
    let seat_state = SeatState::new(&globals, &qh);
    let manager = DataDeviceManagerState::bind(&globals, &qh)?;
    let pixels = globals.bind::<WpSinglePixelBufferManagerV1, _, _>(&qh, 1..=1, ())?;
    let viewporter = globals.bind::<WpViewporter, _, _>(&qh, 1..=1, ())?;
    let pointers = globals.bind::<ZwlrVirtualPointerManagerV1, _, _>(&qh, 1..=1, ())?;

    let seat = seat_state.seats().next().ok_or("no wl_seat")?;
    let vpointer = pointers.create_virtual_pointer(Some(&seat), &qh, ());
    let device = manager.get_data_device(&qh, &seat);
    let keyboard = match mode {
        Mode::Keys => {
            if !present
                .iter()
                .any(|g| g.interface == "zwp_virtual_keyboard_manager_v1")
            {
                eprintln!("client: missing zwp_virtual_keyboard_manager_v1");
                return Ok(ExitCode::from(2));
            }
            let keyboards = globals.bind::<ZwpVirtualKeyboardManagerV1, _, _>(&qh, 1..=1, ())?;
            Some(virtual_keyboard(&keyboards, &seat, &qh)?)
        }
        _ => None,
    };

    let surface = compositor.create_surface(&qh);
    let viewport = viewporter.get_viewport(&surface, &qh, ());
    let layer =
        layer_shell.create_layer_surface(&qh, surface, Layer::Top, Some("dnd_client"), None);
    layer.set_anchor(Anchor::TOP | Anchor::LEFT);
    layer.set_size(SIZE, SIZE);
    layer.set_keyboard_interactivity(KeyboardInteractivity::None);
    layer.commit();

    let mut client = Client {
        registry_state: RegistryState::new(&globals),
        output_state: OutputState::new(&globals, &qh),
        seat_state,
        manager,
        device,
        vpointer,
        layer,
        viewport,
        buffer: pixels.create_u32_rgba_buffer(u32::MAX, u32::MAX, u32::MAX, u32::MAX, &qh, ()),
        pointer: None,
        source: None,
        mimes,
        uris,
        target,
        points,
        keyboard,
        steps,
        conn: conn.clone(),
        qh: qh.clone(),
        mode,
        tries: 0,
        step: Step::Setup,
        configured: false,
        start: Instant::now(),
        exit: None,
    };

    while client.exit.is_none() {
        event_queue.blocking_dispatch(&mut client)?;
    }
    // A hang-up drops unread requests (such as `finish`), so wait until Sway has read them.
    conn.roundtrip()?;
    Ok(ExitCode::from(client.exit.unwrap_or(2)))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// The source actions and the hold in milliseconds before the release.
    Send(DndAction, u64),
    /// The action the target sets and the hold in milliseconds before the release.
    Receive(DndAction, u64),
    /// Two clicks, this many milliseconds apart.
    Click(u64),
    /// A press, motions, a hold of this many milliseconds and a release.
    Band(u64),
    /// The key steps of `Client::steps`.
    Keys,
}

#[derive(Clone, PartialEq, Eq)]
enum KeyStep {
    /// A press and release of this evdev key code.
    Key(u32),
    /// A press and release of each evdev key code, in order.
    Type(Vec<u32>),
    /// A press and release of this evdev key code with Control held.
    Ctrl(u32),
    Alt(u32),
    CtrlShift(u32),
    /// A left click at this output position with Control held.
    CtrlClick(u32, u32),
    /// A left click at this output position.
    Click(u32, u32),
    /// A right click at this output position.
    RightClick(u32, u32),
    /// A motion to this output position.
    Move(u32, u32),
    /// A pause of this many milliseconds.
    Wait(u64),
}

/// The `us` evdev key code of `c`.
fn char_code(c: char) -> Option<u32> {
    const ROWS: [(&str, u32); 4] = [
        ("1234567890", 2),
        ("qwertyuiop", 16),
        ("asdfghjkl", 30),
        ("zxcvbnm", 44),
    ];
    if c == '.' {
        return Some(KEY_DOT);
    }
    ROWS.iter()
        .find_map(|(row, first)| Some(first + row.find(c)? as u32))
}

fn key_step(arg: &str) -> Option<KeyStep> {
    let code = match arg {
        "up" => KEY_UP,
        "down" => KEY_DOWN,
        "ctrl+backspace" => return Some(KeyStep::Ctrl(KEY_BACKSPACE)),
        "alt+backspace" => return Some(KeyStep::Alt(KEY_BACKSPACE)),
        "ctrl+left" => return Some(KeyStep::Ctrl(KEY_LEFT)),
        "ctrl+right" => return Some(KeyStep::Ctrl(KEY_RIGHT)),
        "alt+left" => return Some(KeyStep::Alt(KEY_LEFT)),
        "alt+right" => return Some(KeyStep::Alt(KEY_RIGHT)),
        "ctrl+shift+left" => return Some(KeyStep::CtrlShift(KEY_LEFT)),
        "ctrl+shift+right" => return Some(KeyStep::CtrlShift(KEY_RIGHT)),
        "left" => KEY_LEFT,
        "right" => KEY_RIGHT,
        "enter" => KEY_ENTER,
        "escape" => KEY_ESC,
        "f2" => KEY_F2,
        "home" => KEY_HOME,
        "backspace" => KEY_BACKSPACE,
        "delete" => KEY_DELETE,
        _ => {
            let mut letter = arg.strip_prefix("ctrl+shift+").unwrap_or_default().chars();
            if let (Some(c @ 'a'..='z'), None) = (letter.next(), letter.next()) {
                return Some(KeyStep::CtrlShift(char_code(c)?));
            }
            let mut letter = arg.strip_prefix("ctrl+").unwrap_or_default().chars();
            if let (Some(c @ 'a'..='z'), None) = (letter.next(), letter.next()) {
                return Some(KeyStep::Ctrl(char_code(c)?));
            }
            if let Some(text) = arg.strip_prefix("type:") {
                let codes = text.chars().map(char_code).collect::<Option<Vec<_>>>()?;
                return (!codes.is_empty()).then_some(KeyStep::Type(codes));
            }
            let point = |rest: &str| -> Option<(u32, u32)> {
                let (x, y) = rest.split_once(':')?;
                Some((x.parse().ok()?, y.parse().ok()?))
            };
            if let Some(rest) = arg.strip_prefix("click:") {
                let (x, y) = point(rest)?;
                return Some(KeyStep::Click(x, y));
            }
            if let Some(rest) = arg.strip_prefix("rclick:") {
                let (x, y) = point(rest)?;
                return Some(KeyStep::RightClick(x, y));
            }
            if let Some(ms) = arg.strip_prefix("wait:") {
                return Some(KeyStep::Wait(ms.parse().ok()?));
            }
            if let Some(rest) = arg.strip_prefix("move:") {
                let (x, y) = point(rest)?;
                return Some(KeyStep::Move(x, y));
            }
            let (x, y) = point(arg.strip_prefix("ctrl+click:")?)?;
            return Some(KeyStep::CtrlClick(x, y));
        }
    };
    Some(KeyStep::Key(code))
}

/// MIME types and URIs are empty in receive, click, band and keys mode; the points are the
/// further band points or the send `--via` points; the key steps are empty outside keys mode.
type Args = (
    Mode,
    Vec<String>,
    (u32, u32),
    Vec<String>,
    Vec<(u32, u32)>,
    Vec<KeyStep>,
);

fn parse_args(mut args: Vec<String>) -> Option<Args> {
    if let [flag, steps @ ..] = args.as_slice()
        && flag == "--keys"
    {
        let steps = steps
            .iter()
            .map(|arg| key_step(arg))
            .collect::<Option<Vec<_>>>()?;
        if steps.is_empty() {
            return None;
        }
        let none = (Vec::new(), (0, 0), Vec::new(), Vec::new());
        return Some((Mode::Keys, none.0, none.1, none.2, none.3, steps));
    }
    if args.first().is_some_and(|flag| flag == "--receive") {
        let (mut action, mut hold) = (DndAction::Copy, 0);
        args.remove(0);
        loop {
            match args.first().map(String::as_str) {
                Some("--move") => {
                    action = DndAction::Move;
                    args.remove(0);
                }
                Some("--hold") => {
                    hold = args.get(1)?.parse().ok()?;
                    args.drain(..2);
                }
                _ => break,
            }
        }
        let [x, y] = args.as_slice() else {
            return None;
        };
        let target = (x.parse().ok()?, y.parse().ok()?);
        return Some((
            Mode::Receive(action, hold),
            Vec::new(),
            target,
            Vec::new(),
            Vec::new(),
            Vec::new(),
        ));
    }
    if let [flag, hold, coords @ ..] = args.as_slice()
        && flag == "--band"
    {
        if coords.len() < 4 || coords.len() % 2 != 0 {
            return None;
        }
        let mut points = coords
            .chunks(2)
            .map(|p| Some((p[0].parse().ok()?, p[1].parse().ok()?)))
            .collect::<Option<Vec<(u32, u32)>>>()?;
        let target = points.remove(0);
        return Some((
            Mode::Band(hold.parse().ok()?),
            Vec::new(),
            target,
            Vec::new(),
            points,
            Vec::new(),
        ));
    }
    if let [flag, x, y, gap] = args.as_slice()
        && flag == "--click"
    {
        let target = (x.parse().ok()?, y.parse().ok()?);
        return Some((
            Mode::Click(gap.parse().ok()?),
            Vec::new(),
            target,
            Vec::new(),
            Vec::new(),
            Vec::new(),
        ));
    }
    let mut actions = DndAction::Copy | DndAction::Move;
    let mut mimes = vec!["text/uri-list".into(), "text/plain;charset=utf-8".into()];
    let mut hold = 0;
    let mut via = Vec::new();
    loop {
        match args.first().map(String::as_str) {
            Some("--move") => {
                actions = DndAction::Move;
                args.remove(0);
            }
            Some("--mime") => {
                mimes = vec![args.get(1)?.clone()];
                args.drain(..2);
            }
            Some("--hold") => {
                hold = args.get(1)?.parse().ok()?;
                args.drain(..2);
            }
            Some("--via") => {
                via.push((args.get(1)?.parse().ok()?, args.get(2)?.parse().ok()?));
                args.drain(..3);
            }
            _ => break,
        }
    }
    let [x, y, uris @ ..] = args.as_slice() else {
        return None;
    };
    if uris.is_empty() {
        return None;
    }
    Some((
        Mode::Send(actions, hold),
        mimes,
        (x.parse().ok()?, y.parse().ok()?),
        uris.to_vec(),
        via,
        Vec::new(),
    ))
}

/// A virtual keyboard with a fixed `us` keymap (no user include paths or `XKB_DEFAULT_*`), and
/// the Control modifier mask of that keymap.
fn virtual_keyboard(
    manager: &ZwpVirtualKeyboardManagerV1,
    seat: &WlSeat,
    qh: &QueueHandle<Client>,
) -> Result<(ZwpVirtualKeyboardV1, u32, u32, u32), Box<dyn Error>> {
    use xkbcommon::xkb;
    let mut ctx =
        xkb::Context::new(xkb::CONTEXT_NO_DEFAULT_INCLUDES | xkb::CONTEXT_NO_ENVIRONMENT_NAMES);
    ctx.include_path_append("/usr/share/X11/xkb".as_ref());
    let keymap = xkb::Keymap::new_from_names(
        &ctx,
        "evdev",
        "pc105",
        "us",
        "",
        None,
        xkb::KEYMAP_COMPILE_NO_FLAGS,
    )
    .ok_or("client: keymap compile failed")?;
    let mut text = keymap
        .get_as_string(xkb::KEYMAP_FORMAT_TEXT_V1)
        .into_bytes();
    text.push(0);
    let fd = rustix::fs::memfd_create("dnd_client-keymap", rustix::fs::MemfdFlags::CLOEXEC)?;
    let mut file = File::from(fd);
    file.write_all(&text)?;
    let keyboard = manager.create_virtual_keyboard(seat, qh, ());
    // 1: xkb_v1.
    keyboard.keymap(1, file.as_fd(), text.len() as u32);
    let ctrl = 1 << keymap.mod_get_index(xkb::MOD_NAME_CTRL);
    let shift = 1 << keymap.mod_get_index(xkb::MOD_NAME_SHIFT);
    let alt = 1 << keymap.mod_get_index(xkb::MOD_NAME_ALT);
    Ok((keyboard, ctrl, shift, alt))
}

/// Each step waits for the event that it names.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Step {
    /// The first configure and the `wl_pointer`.
    Setup,
    /// `wl_pointer.enter` on the source surface.
    Enter,
    /// `wl_pointer.button` pressed.
    Press,
    /// The sync after `start_drag`.
    DragSync,
    /// `wl_data_source.target`: the drop target's `accept` after the motion to it.
    Target,
    /// The sync after that `target`, so that the target's `set_actions` is in.
    TargetSync,
    Released,
    /// Receive: the sync after the motion to the source position.
    SourceSync,
    /// Receive: the sync after the press.
    PressSync,
    /// Receive: a drag `enter` on the client surface; each sync before it moves again.
    DragEnter,
    /// Receive: `drop` on the client surface.
    Drop,
    /// Click: the sync after the motion to the click position.
    ClickSync,
    /// Click: the sync after the clicks.
    ClickedSync,
    /// Band: the sync after the motion to the first point.
    BandSync,
    /// Band: the sync after the release.
    BandReleasedSync,
    /// Keys: the sync after the keymap.
    KeysSync,
    /// Keys: the sync after the steps.
    KeysSentSync,
}

struct Client {
    registry_state: RegistryState,
    output_state: OutputState,
    seat_state: SeatState,
    manager: DataDeviceManagerState,
    device: DataDevice,
    vpointer: ZwlrVirtualPointerV1,
    layer: LayerSurface,
    viewport: WpViewport,
    buffer: WlBuffer,
    pointer: Option<WlPointer>,
    /// Kept until `dnd_finished` or `cancelled`: dropping it cancels the drag.
    source: Option<DragSource>,
    mimes: Vec<String>,
    uris: Vec<String>,
    target: (u32, u32),
    /// Band: the points after `target`; send: the `--via` points before it.
    points: Vec<(u32, u32)>,
    /// Keys: the virtual keyboard and its Control and Shift modifier masks.
    keyboard: Option<(ZwpVirtualKeyboardV1, u32, u32, u32)>,
    steps: Vec<KeyStep>,
    conn: Connection,
    qh: QueueHandle<Client>,
    mode: Mode,
    /// Receive: motions to the client surface so far.
    tries: u32,
    step: Step,
    configured: bool,
    start: Instant,
    exit: Option<u8>,
}

impl Client {
    fn time(&self) -> u32 {
        self.start.elapsed().as_millis() as u32
    }

    /// Logical size of the first output: the extent of `motion_absolute`.
    fn extent(&self) -> Option<(u32, u32)> {
        let output = self.output_state.outputs().next()?;
        let (w, h) = self.output_state.info(&output)?.logical_size?;
        Some((w as u32, h as u32))
    }

    /// Only called after `start` saw an extent.
    fn move_to(&self, (x, y): (u32, u32)) {
        let (w, h) = self.extent().expect("output size");
        self.vpointer.motion_absolute(self.time(), x, y, w, h);
        self.vpointer.frame();
    }

    fn button(&self, button: u32, state: ButtonState) {
        self.vpointer.button(self.time(), button, state);
        self.vpointer.frame();
    }

    fn click(&self, button: u32) {
        self.button(button, ButtonState::Pressed);
        self.button(button, ButtonState::Released);
    }

    fn start(&mut self) {
        let ready = self.configured && self.pointer.is_some() && self.extent().is_some();
        if self.step != Step::Setup || !ready {
            return;
        }
        match self.mode {
            Mode::Receive(..) => {
                self.step = Step::SourceSync;
                self.move_to(self.target);
                self.sync();
            }
            Mode::Click(_) => {
                self.step = Step::ClickSync;
                self.move_to(self.target);
                self.sync();
            }
            Mode::Band(_) => {
                self.step = Step::BandSync;
                self.move_to(self.target);
                self.sync();
            }
            Mode::Keys => {
                self.step = Step::KeysSync;
                self.sync();
            }
            Mode::Send(..) => {
                self.step = Step::Enter;
                self.move_to((SIZE / 2, SIZE / 2));
            }
        }
    }

    fn sync(&self) {
        self.conn.display().sync(&self.qh, ());
    }

    fn flush(&mut self) -> bool {
        if let Err(e) = self.conn.flush() {
            eprintln!("client: flush error {e}");
            self.exit = Some(2);
            return false;
        }
        true
    }

    /// wlroots does not update the modifiers from a virtual keyboard's keys, so the modifiers
    /// are sent too, as `wtype` does.
    fn key_step(&mut self, step: KeyStep) -> bool {
        let Some((keyboard, ctrl, shift, alt)) = self.keyboard.clone() else {
            return false;
        };
        let start = self.start;
        let key = |code, state| keyboard.key(start.elapsed().as_millis() as u32, code, state);
        match step {
            KeyStep::Key(code) => {
                key(code, 1);
                key(code, 0);
            }
            KeyStep::Type(codes) => {
                for code in codes {
                    key(code, 1);
                    key(code, 0);
                }
            }
            KeyStep::Click(x, y) => {
                self.move_to((x, y));
                self.click(BTN_LEFT);
            }
            KeyStep::RightClick(x, y) => {
                self.move_to((x, y));
                self.click(BTN_RIGHT);
            }
            KeyStep::Move(x, y) => self.move_to((x, y)),
            KeyStep::Wait(ms) => sleep(Duration::from_millis(ms)),
            KeyStep::Ctrl(code) | KeyStep::Alt(code) => {
                let (modifier, mask) = if matches!(step, KeyStep::Alt(_)) {
                    (KEY_LEFTALT, alt)
                } else {
                    (KEY_LEFTCTRL, ctrl)
                };
                key(modifier, 1);
                keyboard.modifiers(mask, 0, 0, 0);
                key(code, 1);
                key(code, 0);
                key(modifier, 0);
                keyboard.modifiers(0, 0, 0, 0);
            }
            KeyStep::CtrlShift(code) => {
                key(KEY_LEFTCTRL, 1);
                key(KEY_LEFTSHIFT, 1);
                keyboard.modifiers(ctrl | shift, 0, 0, 0);
                key(code, 1);
                key(code, 0);
                key(KEY_LEFTSHIFT, 0);
                key(KEY_LEFTCTRL, 0);
                keyboard.modifiers(0, 0, 0, 0);
            }
            KeyStep::CtrlClick(x, y) => {
                key(KEY_LEFTCTRL, 1);
                keyboard.modifiers(ctrl, 0, 0, 0);
                if !self.flush() {
                    return false;
                }
                sleep(Duration::from_millis(50));
                self.move_to((x, y));
                self.click(BTN_LEFT);
                if !self.flush() {
                    return false;
                }
                sleep(Duration::from_millis(50));
                key(KEY_LEFTCTRL, 0);
                keyboard.modifiers(0, 0, 0, 0);
            }
        }
        self.flush()
    }
}

impl LayerShellHandler for Client {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        eprintln!("client: layer surface closed");
        self.exit = Some(2);
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &LayerSurface,
        _: LayerSurfaceConfigure,
        _: u32,
    ) {
        if self.configured {
            return;
        }
        self.viewport.set_destination(SIZE as i32, SIZE as i32);
        let surface = self.layer.wl_surface();
        surface.attach(Some(&self.buffer), 0, 0);
        surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
        self.layer.commit();
        self.configured = true;
        self.start();
    }
}

impl SeatHandler for Client {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer && self.pointer.is_none() {
            self.pointer = Some(
                self.seat_state
                    .get_pointer(qh, &seat)
                    .expect("seat reported a pointer"),
            );
            self.start();
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: WlSeat,
        _: Capability,
    ) {
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat) {}
}

impl PointerHandler for Client {
    fn pointer_frame(
        &mut self,
        conn: &Connection,
        qh: &QueueHandle<Self>,
        _: &WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            match event.kind {
                PointerEventKind::Enter { .. }
                    if self.step == Step::Enter && &event.surface == self.layer.wl_surface() =>
                {
                    self.step = Step::Press;
                    self.button(BTN_LEFT, ButtonState::Pressed);
                }
                PointerEventKind::Press { serial, .. } if self.step == Step::Press => {
                    let Mode::Send(actions, _) = self.mode else {
                        continue;
                    };
                    // The source's actions are set at creation: `set_actions` may be sent only once.
                    let source =
                        self.manager
                            .create_drag_and_drop_source(qh, self.mimes.iter(), actions);
                    source.start_drag(&self.device, self.layer.wl_surface(), None, serial);
                    self.source = Some(source);
                    println!("client drag started");
                    self.step = Step::DragSync;
                    conn.display().sync(qh, ());
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<WlCallback, ()> for Client {
    fn event(
        client: &mut Self,
        _: &WlCallback,
        event: wl_callback::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        let wl_callback::Event::Done { .. } = event else {
            return;
        };
        match client.step {
            Step::DragSync => {
                // Flushed so that each motion reaches the desktop in its own frame, as the band's.
                for point in client.points.clone() {
                    client.move_to(point);
                    if !client.flush() {
                        return;
                    }
                    sleep(Duration::from_millis(50));
                }
                client.step = Step::Target;
                client.move_to(client.target);
            }
            Step::TargetSync => {
                if let Mode::Send(_, hold @ 1..) = client.mode {
                    if !client.flush() {
                        return;
                    }
                    sleep(Duration::from_millis(hold));
                }
                client.step = Step::Released;
                client.button(BTN_LEFT, ButtonState::Released);
            }
            Step::SourceSync => {
                // The new virtual pointer adds the seat's pointer capability; the desktop then
                // makes a new `wl_pointer`. A press before that arrives at Sway is lost.
                sleep(Duration::from_millis(50));
                client.step = Step::PressSync;
                client.button(BTN_LEFT, ButtonState::Pressed);
                client.sync();
            }
            Step::ClickSync => {
                let Mode::Click(gap) = client.mode else {
                    return;
                };
                // As before the receive press: the new virtual pointer must reach the desktop first.
                sleep(Duration::from_millis(50));
                client.click(BTN_LEFT);
                // Flushed so that the gap also passes between the clicks at the compositor.
                if let Err(e) = client.conn.flush() {
                    eprintln!("client: flush error {e}");
                    client.exit = Some(2);
                    return;
                }
                sleep(Duration::from_millis(gap));
                client.click(BTN_LEFT);
                client.step = Step::ClickedSync;
                client.sync();
            }
            Step::ClickedSync => {
                println!("client clicked");
                client.exit = Some(0);
            }
            Step::BandSync => {
                let Mode::Band(hold) = client.mode else {
                    return;
                };
                // As before the receive press: the new virtual pointer must reach the desktop first.
                sleep(Duration::from_millis(50));
                client.button(BTN_LEFT, ButtonState::Pressed);
                // Flushed so that each motion reaches the desktop in its own frame.
                for i in 0..=client.points.len() {
                    if i > 0 {
                        client.move_to(client.points[i - 1]);
                    }
                    if let Err(e) = client.conn.flush() {
                        eprintln!("client: flush error {e}");
                        client.exit = Some(2);
                        return;
                    }
                    if i > 0 {
                        sleep(Duration::from_millis(50));
                    }
                }
                println!("client band moved");
                sleep(Duration::from_millis(hold));
                client.button(BTN_LEFT, ButtonState::Released);
                client.step = Step::BandReleasedSync;
                client.sync();
            }
            Step::BandReleasedSync => {
                println!("client band released");
                client.exit = Some(0);
            }
            Step::KeysSync => {
                // As before the receive press: the new keyboard and pointer must reach the desktop first.
                sleep(Duration::from_millis(50));
                for step in client.steps.clone() {
                    if !client.key_step(step) {
                        return;
                    }
                    sleep(Duration::from_millis(50));
                }
                println!("client keys sent");
                client.step = Step::KeysSentSync;
                client.sync();
            }
            Step::KeysSentSync => client.exit = Some(0),
            Step::PressSync => {
                client.step = Step::DragEnter;
                client.tries = 1;
                client.move_to((SIZE / 2, SIZE / 2));
                client.sync();
            }
            // The desktop starts the drag some time after the press: move until `enter` arrives.
            Step::DragEnter => {
                if client.tries >= ENTER_TRIES {
                    eprintln!("client: no drag enter");
                    client.exit = Some(1);
                    return;
                }
                sleep(Duration::from_millis(20));
                client.tries += 1;
                client.move_to((SIZE / 2 + client.tries % 2, SIZE / 2));
                client.sync();
            }
            _ => {}
        }
    }
}

impl DataSourceHandler for Client {
    fn accept_mime(
        &mut self,
        conn: &Connection,
        qh: &QueueHandle<Self>,
        _: &WlDataSource,
        _: Option<String>,
    ) {
        // The target's answer to the enter: a sync after the motion alone races it.
        if self.step == Step::Target {
            self.step = Step::TargetSync;
            conn.display().sync(qh, ());
        }
    }

    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        mime: String,
        mut fd: WritePipe,
    ) {
        let body: String = self.uris.iter().map(|uri| format!("{uri}\r\n")).collect();
        if let Err(e) = fd.write_all(body.as_bytes()) {
            eprintln!("client: send error {e}");
        }
        println!("client send mime={mime}");
    }

    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {
        // Sway 1.12 (wlroots) also sends `cancelled` after `dnd_finished`, when the offer is destroyed.
        if self.exit.is_some() {
            return;
        }
        println!("client cancelled");
        self.source = None;
        self.exit = Some(1);
    }

    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {}

    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {
        println!("client finished");
        self.source = None;
        self.exit = Some(0);
    }

    fn action(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource, _: DndAction) {}
}

fn drag_offer(data_device: &WlDataDevice) -> Option<DragOffer> {
    data_device.data::<DataDeviceData>()?.drag_offer()
}

/// Same format as the desktop's `dnd::actions`.
fn actions(actions: DndAction) -> String {
    let names: Vec<&str> = [
        (DndAction::Copy, "copy"),
        (DndAction::Move, "move"),
        (DndAction::Ask, "ask"),
    ]
    .into_iter()
    .filter(|(flag, _)| actions.contains(*flag))
    .map(|(_, name)| name)
    .collect();
    if names.is_empty() {
        "none".into()
    } else {
        names.join(",")
    }
}

impl DataDeviceHandler for Client {
    fn enter(
        &mut self,
        conn: &Connection,
        _: &QueueHandle<Self>,
        data_device: &WlDataDevice,
        _: f64,
        _: f64,
        surface: &WlSurface,
    ) {
        if self.step != Step::DragEnter || surface != self.layer.wl_surface() {
            return;
        }
        let Some(offer) = drag_offer(data_device) else {
            return;
        };
        self.step = Step::Drop;
        eprintln!("client: drag enter after {} motions", self.tries);
        let mimes = offer.with_mime_types(|mimes| mimes.join(","));
        println!(
            "client enter mimes={mimes} source_actions={}",
            actions(offer.source_actions)
        );
        // Sent before the release on the same connection, so the compositor has them first.
        if offer.with_mime_types(|mimes| mimes.iter().any(|m| m == URI_LIST)) {
            offer.accept_mime_type(offer.serial, Some(URI_LIST.into()));
            let Mode::Receive(action, hold) = self.mode else {
                unreachable!("only receive mode reaches Step::DragEnter");
            };
            offer.set_actions(action, action);
            if hold > 0 {
                if let Err(e) = conn.flush() {
                    eprintln!("client: flush error {e}");
                }
                sleep(Duration::from_millis(hold));
            }
        } else {
            eprintln!("client: no text/uri-list");
            self.exit = Some(1);
        }
        self.button(BTN_LEFT, ButtonState::Released);
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice, _: f64, _: f64) {}

    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn drop_performed(
        &mut self,
        conn: &Connection,
        _: &QueueHandle<Self>,
        data_device: &WlDataDevice,
    ) {
        if self.step != Step::Drop || self.exit.is_some() {
            return;
        }
        let Some(offer) = drag_offer(data_device) else {
            return;
        };
        let mut text = String::new();
        // Blocking read: the source writes once the compositor forwards the receive request.
        let read = offer.receive(URI_LIST.into()).and_then(|mut pipe| {
            conn.flush().map_err(std::io::Error::other)?;
            pipe.read_to_string(&mut text)
        });
        if let Err(e) = read {
            eprintln!("client: read error {e}");
            offer.destroy();
            self.exit = Some(1);
            return;
        }
        for line in text.lines() {
            if !line.is_empty() && !line.starts_with('#') {
                println!("client uri={line}");
            }
        }
        offer.finish();
        offer.destroy();
        println!("client received");
        self.exit = Some(0);
    }
}

impl DataOfferHandler for Client {
    fn source_actions(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: DndAction,
    ) {
    }

    fn selected_action(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: DndAction,
    ) {
    }
}

impl CompositorHandler for Client {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: i32,
    ) {
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlSurface, _: u32) {}

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Client {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.start();
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.start();
    }

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ProvidesRegistryState for Client {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }

    registry_handlers![OutputState, SeatState];
}

delegate_noop!(Client: WpViewporter);
delegate_noop!(Client: WpViewport);
delegate_noop!(Client: WpSinglePixelBufferManagerV1);
delegate_noop!(Client: ignore WlBuffer);
delegate_noop!(Client: ZwlrVirtualPointerManagerV1);
delegate_noop!(Client: ZwlrVirtualPointerV1);
delegate_noop!(Client: ZwpVirtualKeyboardManagerV1);
delegate_noop!(Client: ZwpVirtualKeyboardV1);
delegate_registry!(Client);
smithay_client_toolkit::delegate_dispatch2!(Client);
