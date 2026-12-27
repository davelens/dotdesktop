//! Drag and drop spike: logs incoming drags and reads `text/uri-list`, and drags the URI of an
//! icon of the icon grid out after a motion past the drag threshold. A double-click on an icon
//! opens its entry. Every left press first updates the selection (`State::press_select`); a left
//! drag on the empty desktop is the rubber band (`select::Band`); a left press with Ctrl on an
//! icon toggles it, with no drag or double-click. The seat's keyboards (`keys.rs`) live here with
//! the pointers. The dnd core replaces it in M3.

use std::io::{ErrorKind, Read, Write};

use calloop::{LoopHandle, PostAction};
use smithay_client_toolkit::{
    data_device_manager::{
        DataDeviceManagerState, WritePipe,
        data_device::{DataDevice, DataDeviceData, DataDeviceHandler},
        data_offer::{DataOfferHandler, DragOffer},
        data_source::{DataSourceHandler, DragSource},
    },
    reexports::client::{
        Connection, Proxy, QueueHandle,
        globals::{BindError, GlobalList},
        protocol::{
            wl_data_device::WlDataDevice, wl_data_device_manager::DndAction,
            wl_data_source::WlDataSource, wl_keyboard::WlKeyboard, wl_pointer::WlPointer,
            wl_seat::WlSeat, wl_surface::WlSurface,
        },
    },
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::KeyboardData,
        pointer::{PointerData, PointerEvent, PointerEventKind, PointerHandler},
    },
    shell::WaylandSurface,
};

use crate::{State, select::Band};

const URI_LIST: &str = "text/uri-list";
const BTN_LEFT: u32 = 0x110;

pub struct Dnd {
    manager: DataDeviceManagerState,
    seat_state: SeatState,
    devices: Vec<DataDevice>,
    pointers: Vec<WlPointer>,
    keyboards: Vec<WlKeyboard>,
    /// Last `selected_action` of the current drag, to log only changes.
    action: Option<DndAction>,
    /// The outgoing drag and its URI; dropping it destroys the `wl_data_source`.
    source: Option<(DragSource, String)>,
    /// Last `action` of the outgoing drag, to log only changes.
    source_action: Option<DndAction>,
    /// The left press that a motion past the threshold turns into a drag.
    press: Option<Press>,
    /// The left press on the empty desktop: a motion past the threshold starts the rubber band.
    band: Option<Band>,
    /// Pointer, icon surface and time of the last left press on an icon, for double-clicks.
    last_press: Option<((WlPointer, WlSurface), u32)>,
    loop_handle: LoopHandle<'static, State>,
}

impl Dnd {
    pub fn bind(
        globals: &GlobalList,
        qh: &QueueHandle<State>,
        loop_handle: LoopHandle<'static, State>,
    ) -> Result<Dnd, BindError> {
        let manager = DataDeviceManagerState::bind(globals, qh)?;
        let seat_state = SeatState::new(globals, qh);
        let devices = seat_state
            .seats()
            .map(|seat| manager.get_data_device(qh, &seat))
            .collect();
        Ok(Dnd {
            manager,
            seat_state,
            devices,
            pointers: Vec::new(),
            keyboards: Vec::new(),
            action: None,
            source: None,
            source_action: None,
            press: None,
            band: None,
            last_press: None,
            loop_handle,
        })
    }
}

impl State {
    fn dnd(&mut self) -> &mut Dnd {
        self.dnd
            .as_mut()
            .expect("seat and data device events only arrive when Dnd is bound")
    }
}

fn drag_offer(data_device: &WlDataDevice) -> Option<DragOffer> {
    data_device.data::<DataDeviceData>()?.drag_offer()
}

fn has_uri_list(offer: &DragOffer) -> bool {
    offer.with_mime_types(|mimes| mimes.iter().any(|m| m == URI_LIST))
}

/// URIs of a `text/uri-list` body (RFC 2483), raw: no percent-decoding.
pub fn uri_list(text: &str) -> Vec<&str> {
    text.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line))
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect()
}

pub fn actions(actions: DndAction) -> String {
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

impl DataDeviceHandler for State {
    fn enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        data_device: &WlDataDevice,
        _: f64,
        _: f64,
        _: &WlSurface,
    ) {
        let Some(offer) = drag_offer(data_device) else {
            return;
        };
        self.dnd().action = None;
        let mimes = offer.with_mime_types(|mimes| mimes.join(","));
        println!(
            "dnd enter mimes={mimes} source_actions={}",
            actions(offer.source_actions)
        );
        if has_uri_list(&offer) {
            offer.accept_mime_type(offer.serial, Some(URI_LIST.into()));
            offer.set_actions(DndAction::Copy | DndAction::Move, DndAction::Copy);
        } else {
            offer.accept_mime_type(offer.serial, None);
            offer.set_actions(DndAction::empty(), DndAction::empty());
            println!("dnd reject");
        }
    }

    fn leave(&mut self, _: &Connection, _: &QueueHandle<Self>, data_device: &WlDataDevice) {
        // SCTK keeps the offer after a leave only when it was dropped.
        if drag_offer(data_device).is_none() {
            println!("dnd leave");
        }
    }

    fn motion(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice, _: f64, _: f64) {}

    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataDevice) {}

    fn drop_performed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        data_device: &WlDataDevice,
    ) {
        let Some(offer) = drag_offer(data_device) else {
            return;
        };
        println!(
            "dnd drop x={} y={}",
            offer.x.round() as i32,
            offer.y.round() as i32
        );
        if !has_uri_list(&offer) {
            return;
        }
        let pipe = match offer.receive(URI_LIST.into()) {
            Ok(pipe) => pipe,
            Err(e) => {
                eprintln!("dnd error {e}");
                offer.destroy();
                return;
            }
        };
        let reader = offer.clone();
        let mut bytes = Vec::new();
        let inserted = self
            .dnd()
            .loop_handle
            .insert_source(pipe, move |(), file, _| {
                let mut buf = [0; 4096];
                match (&**file).read(&mut buf) {
                    Ok(0) => {
                        let text = String::from_utf8_lossy(&bytes);
                        for uri in uri_list(&text) {
                            println!("dnd uri={uri}");
                        }
                        println!("dnd finished");
                        reader.finish();
                        reader.destroy();
                        PostAction::Remove
                    }
                    Ok(n) => {
                        bytes.extend_from_slice(&buf[..n]);
                        PostAction::Continue
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => PostAction::Continue,
                    Err(e) => {
                        eprintln!("dnd error {e}");
                        reader.destroy();
                        PostAction::Remove
                    }
                }
            });
        if let Err(e) = inserted {
            eprintln!("dnd error {}", e.error);
            offer.destroy();
        }
    }
}

impl DataOfferHandler for State {
    fn source_actions(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        _: DndAction,
    ) {
    }

    // Runs with the offer's mutex held: do not touch the offer here.
    fn selected_action(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &mut DragOffer,
        action: DndAction,
    ) {
        let dnd = self.dnd();
        if dnd.action != Some(action) {
            dnd.action = Some(action);
            println!("dnd action={}", actions(action));
        }
    }
}

impl SeatHandler for State {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.dnd().seat_state
    }

    fn new_seat(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: WlSeat) {
        let dnd = self.dnd();
        let device = dnd.manager.get_data_device(qh, &seat);
        dnd.devices.push(device);
    }

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        let dnd = self.dnd();
        match capability {
            Capability::Pointer => match dnd.seat_state.get_pointer(qh, &seat) {
                Ok(pointer) => dnd.pointers.push(pointer),
                Err(e) => eprintln!("dnd error {e}"),
            },
            // No repeat; the compositor's keymap.
            Capability::Keyboard => match dnd.seat_state.get_keyboard(qh, &seat, None) {
                Ok(keyboard) => dnd.keyboards.push(keyboard),
                Err(e) => eprintln!("warning: keyboard: {e}"),
            },
            _ => {}
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        seat: WlSeat,
        capability: Capability,
    ) {
        match capability {
            Capability::Pointer => self.dnd().release_pointers(&seat),
            Capability::Keyboard => {
                self.dnd().release_keyboards(&seat);
                self.ctrl = false;
            }
            _ => {}
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: WlSeat) {
        let dnd = self.dnd();
        dnd.devices.retain(|d| d.data().seat() != &seat);
        dnd.release_pointers(&seat);
        dnd.release_keyboards(&seat);
        self.ctrl = false;
    }
}

fn pointer_seat(pointer: &WlPointer) -> Option<&WlSeat> {
    pointer.data::<PointerData<()>>().map(PointerData::seat)
}

impl Dnd {
    fn release_pointers(&mut self, seat: &WlSeat) {
        self.pointers.retain(|pointer| {
            if pointer_seat(pointer) != Some(seat) {
                return true;
            }
            // `release` exists since wl_pointer version 3.
            if pointer.version() >= 3 {
                pointer.release();
            }
            false
        });
    }

    fn release_keyboards(&mut self, seat: &WlSeat) {
        self.keyboards.retain(|keyboard| {
            let data = keyboard.data::<KeyboardData<State, ()>>();
            if data.map(KeyboardData::seat) != Some(seat) {
                return true;
            }
            // `release` exists since wl_keyboard version 3.
            if keyboard.version() >= 3 {
                keyboard.release();
            }
            false
        });
    }
}

/// A left press on an icon, until the release or the drag start.
struct Press {
    pointer: WlPointer,
    /// The pressed surface (icon or label): it holds the implicit grab.
    surface: WlSurface,
    serial: u32,
    position: (f64, f64),
    uri: String,
    /// The press kept a multi-selection: the release selects only this icon.
    select_on_release: bool,
}

/// Motion past this many pixels on either axis after a press starts a drag (GTK's default).
const DRAG_THRESHOLD: f64 = 8.0;
/// Two presses within this many milliseconds are a double-click (GTK's default).
const DOUBLE_CLICK_MS: u32 = 400;

pub fn past_drag_threshold(start: (f64, f64), pos: (f64, f64)) -> bool {
    (pos.0 - start.0).abs() > DRAG_THRESHOLD || (pos.1 - start.1).abs() > DRAG_THRESHOLD
}

/// `last` is the key and time of the previous press.
pub fn is_double_click<K: PartialEq>(last: Option<(K, u32)>, key: &K, time: u32) -> bool {
    last.is_some_and(|(k, t)| &k == key && time.wrapping_sub(t) <= DOUBLE_CLICK_MS)
}

impl PointerHandler for State {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        pointer: &WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            match event.kind {
                PointerEventKind::Press {
                    button: BTN_LEFT,
                    serial,
                    time,
                } => {
                    // Also a press on the edited label: no mouse caret.
                    self.rename_cancel();
                    let hit = self.icons.iter().position(|icon| {
                        icon.surface == event.surface || icon.label.as_ref() == Some(&event.surface)
                    });
                    if let Some(i) = hit.filter(|_| self.ctrl) {
                        let selected = self.icons[i].selected();
                        self.apply_changes(vec![(i, !selected)], qh);
                        self.cursor = Some(self.icons[i].uri.clone());
                        let dnd = self.dnd();
                        dnd.last_press = None;
                        dnd.press = None;
                        continue;
                    }
                    let select_on_release = self.press_select(hit, qh);
                    let Some(icon) = hit.map(|i| &self.icons[i]) else {
                        if &event.surface == self.layer.wl_surface() {
                            let (x, y) = event.position;
                            let start = (x.round() as i32, y.round() as i32);
                            self.dnd().band = Some(Band::new(pointer.clone(), start));
                        }
                        continue;
                    };
                    let key = (pointer.clone(), icon.surface.clone());
                    let (entry, uri) = (icon.entry.clone(), icon.uri.clone());
                    self.cursor = Some(uri.clone());
                    let dnd = self.dnd();
                    if is_double_click(dnd.last_press.take(), &key, time) {
                        dnd.press = None;
                        self.open(&entry, &uri);
                        continue;
                    }
                    dnd.last_press = Some((key, time));
                    dnd.press = Some(Press {
                        pointer: pointer.clone(),
                        surface: event.surface.clone(),
                        serial,
                        position: event.position,
                        uri,
                        select_on_release,
                    });
                }
                PointerEventKind::Release {
                    button: BTN_LEFT, ..
                } => {
                    let dnd = self.dnd();
                    let press = dnd.press.take_if(|p| &p.pointer == pointer);
                    let band = dnd.band.take_if(|b| &b.pointer == pointer);
                    if let Some(press) = press.filter(|p| p.select_on_release) {
                        // `None` when a watch sync removed the icon.
                        let hit = self.icons.iter().position(|icon| {
                            icon.surface == press.surface
                                || icon.label.as_ref() == Some(&press.surface)
                        });
                        if let Some(i) = hit {
                            self.release_select(i, qh);
                        }
                    }
                    if let Some(band) = band {
                        self.band_end(band);
                    }
                }
                PointerEventKind::Motion { .. } => {
                    let on_layer = &event.surface == self.layer.wl_surface();
                    let dnd = self.dnd();
                    if let Some(mut band) = dnd.band.take_if(|b| &b.pointer == pointer && on_layer)
                    {
                        let (x, y) = event.position;
                        let start = (band.start.0 as f64, band.start.1 as f64);
                        if !band.started && past_drag_threshold(start, event.position) {
                            println!("band start x={} y={}", band.start.0, band.start.1);
                            band.started = true;
                        }
                        if band.started {
                            self.band_motion(&mut band, (x.round() as i32, y.round() as i32), qh);
                        }
                        self.dnd().band = Some(band);
                        continue;
                    }
                    let dnd = self.dnd();
                    let Some(press) = dnd.press.take_if(|p| {
                        &p.pointer == pointer
                            && p.surface == event.surface
                            && past_drag_threshold(p.position, event.position)
                    }) else {
                        continue;
                    };
                    dnd.last_press = None;
                    dnd.start_drag(qh, pointer, press);
                }
                _ => {}
            }
        }
    }
}

impl Dnd {
    fn start_drag(&mut self, qh: &QueueHandle<State>, pointer: &WlPointer, press: Press) {
        if self.source.is_some() {
            return;
        }
        let Some(device) = self
            .devices
            .iter()
            .find(|d| Some(d.data().seat()) == pointer_seat(pointer))
        else {
            return;
        };
        // The actions are set only here: `DragSource::set_actions` sends the request twice.
        let source = self
            .manager
            .create_drag_and_drop_source(qh, [URI_LIST], DndAction::Copy);
        // The origin must be the pressed surface: it holds the implicit grab.
        source.start_drag(device, &press.surface, None, press.serial);
        println!("dnd source start uri={}", press.uri);
        self.source = Some((source, press.uri));
        self.source_action = None;
    }
}

impl DataSourceHandler for State {
    fn accept_mime(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        _: Option<String>,
    ) {
    }

    fn send_request(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        mime: String,
        mut fd: WritePipe,
    ) {
        let Some((_, uri)) = &self.dnd().source else {
            return;
        };
        // shortcut: blocking write, move to a calloop source when M3 sends many URIs
        if let Err(e) = fd.write_all(format!("{uri}\r\n").as_bytes()) {
            eprintln!("dnd source error {e}");
        }
        drop(fd);
        println!("dnd source send mime={mime}");
    }

    fn cancelled(&mut self, _: &Connection, _: &QueueHandle<Self>, source: &WlDataSource) {
        let dnd = self.dnd();
        // Sway 1.12 also sends `cancelled` after `dnd_finished`, when the source is already gone.
        if dnd
            .source
            .as_ref()
            .is_some_and(|(s, _)| s.inner() == source)
        {
            println!("dnd source cancelled");
            dnd.source = None;
        }
    }

    fn dnd_dropped(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {
        println!("dnd source dropped");
    }

    fn dnd_finished(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &WlDataSource) {
        println!("dnd source finished");
        self.dnd().source = None;
    }

    fn action(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        action: DndAction,
    ) {
        let dnd = self.dnd();
        if dnd.source_action != Some(action) {
            dnd.source_action = Some(action);
            println!("dnd source action={}", actions(action));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_list_crlf_lines() {
        assert_eq!(
            uri_list("file:///a\r\nfile:///b%20c\r\n"),
            ["file:///a", "file:///b%20c"]
        );
    }

    #[test]
    fn uri_list_lf_lines() {
        assert_eq!(
            uri_list("file:///a\nfile:///b\n"),
            ["file:///a", "file:///b"]
        );
    }

    #[test]
    fn uri_list_skips_comment_lines() {
        assert_eq!(uri_list("# comment\r\nfile:///a\r\n"), ["file:///a"]);
    }

    #[test]
    fn uri_list_without_final_line_end() {
        assert_eq!(
            uri_list("file:///a\r\nfile:///b"),
            ["file:///a", "file:///b"]
        );
    }

    #[test]
    fn uri_list_empty_input() {
        assert!(uri_list("").is_empty());
    }

    #[test]
    fn actions_copy_move() {
        assert_eq!(actions(DndAction::Copy | DndAction::Move), "copy,move");
    }

    #[test]
    fn drag_threshold_is_8_px_exact() {
        assert!(!past_drag_threshold((10.0, 10.0), (18.0, 10.0)));
        assert!(past_drag_threshold((10.0, 10.0), (19.0, 10.0)));
        assert!(!past_drag_threshold((10.0, 10.0), (10.0, 2.0)));
        assert!(past_drag_threshold((10.0, 10.0), (10.0, 1.0)));
        assert!(past_drag_threshold((10.0, 10.0), (1.0, 10.0)));
        assert!(!past_drag_threshold((10.0, 10.0), (2.0, 18.0)));
    }

    #[test]
    fn double_click_same_key_within_400_ms() {
        assert!(is_double_click(Some(("a", 1000)), &"a", 1400));
        assert!(!is_double_click(Some(("a", 1000)), &"a", 1401));
        assert!(!is_double_click(Some(("b", 1000)), &"a", 1100));
        assert!(!is_double_click(None, &"a", 1100));
        assert!(!is_double_click(Some(("a", 1000)), &"a", 999));
        assert!(is_double_click(Some(("a", u32::MAX - 100)), &"a", 100));
    }

    #[test]
    fn actions_none() {
        assert_eq!(actions(DndAction::empty()), "none");
    }
}
