//! Drag and drop in three layers (RUST.md "Layers"): this file is the Wayland side (seat,
//! pointers, keyboards, data device), `machine.rs` the dnd core that turns its input into
//! `DndEvent`s, and `State::dnd_event` the desktop handler (`Drop` events go to `drop.rs`, which
//! copies or moves into the folder icon under the drop or the desktop folder). `Motion` and
//! accepted `Enter` events highlight the folder icon under the pointer (`drop.rs`). Positions are
//! layer-surface coordinates. A motion past the drag threshold drags the URIs of the selected
//! icons (else the pressed one) out, with the pressed icon's raster as the drag icon and the
//! actions `copy` and `move`; the data goes out through a non-blocking calloop source. A
//! double-click on an icon opens its entry. Every left press
//! first updates the selection (`State::press_select`); a left drag on the empty desktop is the
//! rubber band (`select::Band`); a left press with Ctrl on an icon toggles it, with no drag or
//! double-click. The seat's keyboards (`keys.rs`) live here with the pointers. An own drag dropped
//! on the desktop moves the dragged icons (`drop.rs`). The data device also carries the clipboard
//! source: Ctrl+C and Ctrl+X set the selection to the selected icons' URIs
//! (`Registry::clipboard`); the desktop deletes nothing after a cut, the paster moves the files.
//! Ctrl+V reads the selection offer and pastes it (`drop.rs`); a cut paste clears the selection.
//! Each pointer event goes first to the context menu (`menu.rs`), which consumes right presses
//! and the events of an open menu.

mod machine;

use std::io::{ErrorKind, Read, Write};

use rustix::fs::{OFlags, fcntl_setfl};

use calloop::{LoopHandle, PostAction};
use fileops::{GnomeCopiedFiles, Intent, Registry, Transfer, TransferFormat};
use smithay_client_toolkit::{
    data_device_manager::{
        DataDeviceManagerState, ReadPipe, WritePipe,
        data_device::{DataDevice, DataDeviceData, DataDeviceHandler},
        data_offer::{DataOfferHandler, DragOffer},
        data_source::{CopyPasteSource, DataSourceHandler, DragSource},
    },
    reexports::{
        client::{
            Connection, Proxy, QueueHandle,
            globals::{BindError, GlobalList},
            protocol::{
                wl_buffer::WlBuffer, wl_data_device::WlDataDevice,
                wl_data_device_manager::DndAction, wl_data_source::WlDataSource,
                wl_keyboard::WlKeyboard, wl_pointer::WlPointer, wl_seat::WlSeat,
                wl_surface::WlSurface,
            },
        },
        protocols::wp::viewporter::client::wp_viewport::WpViewport,
    },
    seat::{
        Capability, SeatHandler, SeatState,
        keyboard::KeyboardData,
        pointer::{
            CursorIcon, PointerData, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec,
            ThemedPointer,
        },
    },
    shell::WaylandSurface,
};

use crate::{State, icon, select::Band};
use machine::{Core, DndEvent};

pub const BTN_LEFT: u32 = 0x110;

pub struct Dnd {
    manager: DataDeviceManagerState,
    seat_state: SeatState,
    devices: Vec<DataDevice>,
    pointers: Vec<ThemedPointer>,
    keyboards: Vec<WlKeyboard>,
    core: Core,
    /// The outgoing drag, its data and its drag icon surface; dropping the `DragSource` destroys
    /// the `wl_data_source`.
    source: Option<(DragSource, Transfer, Option<DragIcon>)>,
    /// The pressed icon of the last outgoing drag: an own drop puts it under the pointer.
    anchor: Option<String>,
    arranging: bool,
    /// The left press that a motion past the threshold turns into a drag.
    press: Option<Press>,
    /// The left press on the empty desktop: a motion past the threshold starts the rubber band.
    band: Option<Band>,
    /// Pointer, icon surface and time of the last left press on an icon, for double-clicks.
    last_press: Option<((WlPointer, WlSurface), u32)>,
    /// The desktop's current selection source and its data; dropping the source destroys it.
    clipboard: Option<(CopyPasteSource, Transfer)>,
    clipboard_formats: Registry,
    /// The data devices whose last `clipboard offer` line named an offer.
    offered: Vec<WlDataDevice>,
    /// The URIs of another client's drag offer, read at its enter: (enter serial, URIs).
    peek: Option<(u32, Vec<String>)>,
    /// Allowed and preferred actions last set on the current drag offer.
    preferred: Option<(DndAction, DndAction)>,
    /// The last drag position over the desktop, for a new preference when the peek arrives.
    hover: Option<(i32, i32)>,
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
            core: Core::new(Registry::default()),
            source: None,
            anchor: None,
            arranging: false,
            press: None,
            band: None,
            last_press: None,
            clipboard: None,
            clipboard_formats: Registry::clipboard(),
            offered: Vec::new(),
            peek: None,
            preferred: None,
            hover: None,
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

    /// Forgets the presses on a closed layer surface and ends a band.
    pub fn pointer_reset(&mut self) {
        let Some(dnd) = self.dnd.as_mut() else {
            return;
        };
        dnd.press = None;
        dnd.last_press = None;
        if let Some(band) = dnd.band.take() {
            self.band_end(band);
        }
    }

    /// Shows a new shared highlight buffer on the rubber band, when one is drawn.
    pub fn band_show(&self, buffer: &WlBuffer) {
        if let Some(band) = self.dnd.as_ref().and_then(|dnd| dnd.band.as_ref()) {
            band.show(buffer);
        }
    }

    /// The URIs of the running outgoing drag; empty without one.
    pub fn dragged(&self) -> &[String] {
        self.dnd
            .as_ref()
            .and_then(|dnd| dnd.source.as_ref())
            .map_or(&[], |(_, transfer, _)| &transfer.uris)
    }

    pub fn arranging(&self) -> bool {
        self.dnd.as_ref().is_some_and(|dnd| dnd.arranging)
    }

    /// The pressed icon of the last outgoing drag.
    pub fn drag_anchor(&self) -> Option<&str> {
        self.dnd.as_ref().and_then(|dnd| dnd.anchor.as_deref())
    }

    /// The desktop handler: one line per event; `drop.rs` copies or moves the URIs of a `Drop`.
    fn dnd_event(&mut self, event: DndEvent, qh: &QueueHandle<State>) {
        match event {
            DndEvent::Enter {
                formats,
                actions: source_actions,
                pos: (x, y),
            } => {
                let accepted = !formats.is_empty();
                let formats = match accepted {
                    false => "none".into(),
                    true => formats.join(","),
                };
                println!(
                    "dnd event enter formats={formats} source_actions={} x={x} y={y}",
                    actions(source_actions)
                );
                if accepted {
                    self.drop_hover(Some((x, y)), qh);
                }
            }
            DndEvent::Motion { pos } => self.drop_hover(Some(pos), qh),
            DndEvent::Leave => println!("dnd event leave"),
            DndEvent::Drop {
                transfer,
                action,
                pos: (x, y),
                own,
            } => {
                println!(
                    "dnd event drop action={} x={x} y={y} uris={}",
                    actions(action),
                    transfer.uris.len()
                );
                for uri in &transfer.uris {
                    println!("dnd uri={uri}");
                }
                self.drop_files(&transfer.uris, action, (x, y), own);
            }
            DndEvent::SourceDropped { action } => {
                println!("dnd event source-dropped action={}", actions(action))
            }
            DndEvent::SourceFinished { action } => {
                println!("dnd event source-finished action={}", actions(action))
            }
            DndEvent::SourceCancelled => println!("dnd event source-cancelled"),
        }
    }
}

impl State {
    /// A position local to `surface` (the layer surface or an icon or label subsurface) in
    /// layer-surface coordinates.
    pub fn layer_pos(&self, surface: &WlSurface, x: f64, y: f64) -> (i32, i32) {
        let offset = self.icons.iter().find_map(|icon| {
            if &icon.surface == surface {
                Some(icon.position)
            } else if icon.label.as_ref() == Some(surface) {
                let (x, y) = icon.position;
                Some((x + icon::LABEL_OFFSET.0, y + icon::LABEL_OFFSET.1))
            } else {
                None
            }
        });
        let (dx, dy) = offset.unwrap_or((0, 0));
        (x.round() as i32 + dx, y.round() as i32 + dy)
    }
}

fn drag_offer(data_device: &WlDataDevice) -> Option<DragOffer> {
    data_device.data::<DataDeviceData>()?.drag_offer()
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
        qh: &QueueHandle<Self>,
        data_device: &WlDataDevice,
        x: f64,
        y: f64,
        surface: &WlSurface,
    ) {
        let Some(offer) = drag_offer(data_device) else {
            return;
        };
        let mimes = offer.with_mime_types(<[String]>::to_vec);
        println!(
            "dnd enter mimes={} source_actions={}",
            mimes.join(","),
            actions(offer.source_actions)
        );
        let pos = self.layer_pos(surface, x, y);
        // shortcut: an offer that enters during the desktop's own drag counts as its own; another seat's parallel drag would too. Mark the source's data when multi-seat matters.
        let own = self.dnd().source.is_some();
        let (format, event) = self
            .dnd()
            .core
            .enter(&mimes, offer.source_actions, pos, own);
        let dnd = self.dnd();
        (dnd.peek, dnd.preferred, dnd.hover) = (None, None, None);
        if let Some(format) = format {
            offer.accept_mime_type(offer.serial, Some(format.into()));
            // The actions follow in `drop_prefer`, from the enter event's `drop_hover`.
            if !own {
                self.drop_peek(&offer, format, qh);
            }
        } else {
            offer.accept_mime_type(offer.serial, None);
            offer.set_actions(DndAction::empty(), DndAction::empty());
            println!("dnd reject");
        }
        self.dnd_event(event, qh);
    }

    fn leave(&mut self, _: &Connection, qh: &QueueHandle<Self>, data_device: &WlDataDevice) {
        // SCTK keeps the offer after a leave only when it was dropped.
        if drag_offer(data_device).is_none() {
            println!("dnd leave");
        }
        if let Some(event) = self.dnd().core.leave() {
            self.dnd_event(event, qh);
        }
        // A leave follows each drop, also one whose read fails: the highlight never stays.
        self.drop_hover(None, qh);
        let dnd = self.dnd();
        (dnd.peek, dnd.preferred, dnd.hover) = (None, None, None);
    }

    fn motion(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        data_device: &WlDataDevice,
        x: f64,
        y: f64,
    ) {
        let Some(offer) = drag_offer(data_device) else {
            return;
        };
        let pos = self.layer_pos(&offer.surface, x, y);
        if let Some(event) = self.dnd().core.motion(pos) {
            self.dnd_event(event, qh);
        }
    }

    // SCTK keeps the current selection offer and destroys the replaced one.
    fn selection(&mut self, _: &Connection, _: &QueueHandle<Self>, data_device: &WlDataDevice) {
        let Some(offer) = data_device
            .data::<DataDeviceData>()
            .and_then(DataDeviceData::selection_offer)
        else {
            return;
        };
        let mimes = offer.with_mime_types(<[String]>::to_vec);
        println!("clipboard offer mimes={}", mimes.join(","));
        let offered = &mut self.dnd().offered;
        if !offered.contains(data_device) {
            offered.push(data_device.clone());
        }
    }

    fn drop_performed(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        data_device: &WlDataDevice,
    ) {
        let Some(offer) = drag_offer(data_device) else {
            return;
        };
        let pos = self.layer_pos(&offer.surface, offer.x, offer.y);
        println!("dnd drop x={} y={}", pos.0, pos.1);
        let Some(dropped) = self.dnd().core.drop(pos) else {
            return;
        };
        if dropped.mime == machine::ICONS {
            if self.arranging() {
                let uris = self.dragged().to_vec();
                self.move_icons(&uris, pos);
                offer.finish();
            }
            offer.destroy();
            return;
        }
        // Decide before the asynchronous read: a later layout change must not trash a file.
        let trash = self.trash_at(pos).is_some();
        let pipe = match offer.receive(dropped.mime.into()) {
            Ok(pipe) => pipe,
            Err(e) => {
                eprintln!("dnd error {e}");
                offer.destroy();
                return;
            }
        };
        let reader = offer.clone();
        let qh = qh.clone();
        let read = self.dnd().read_all(pipe, "dnd", move |state, bytes| {
            if let Some(bytes) = bytes {
                let mime = dropped.mime;
                let finished = match state.dnd().core.received(dropped, &bytes) {
                    Some(DndEvent::Drop {
                        transfer, action, ..
                    }) if trash => state.trash_drop(&transfer.uris, action),
                    Some(event) => {
                        state.dnd_event(event, &qh);
                        true
                    }
                    None => {
                        eprintln!("dnd error undecodable mime={mime}");
                        false
                    }
                };
                if finished {
                    reader.finish();
                    println!("dnd finished");
                }
            }
            reader.destroy();
        });
        if !read {
            offer.destroy();
        }
    }
}

impl State {
    /// Reads the URIs of another client's offer before the drop, so that `drop_prefer` knows the
    /// sources; until they arrive the preference is copy.
    fn drop_peek(&mut self, offer: &DragOffer, format: &'static str, qh: &QueueHandle<State>) {
        let pipe = match offer.receive(format.into()) {
            Ok(pipe) => pipe,
            Err(e) => return eprintln!("dnd peek error {e}"),
        };
        let serial = offer.serial;
        let qh = qh.clone();
        self.dnd().read_all(pipe, "dnd peek", move |state, bytes| {
            let current = (state.dnd().devices.iter()).find_map(|d| drag_offer(d.inner()));
            if current.is_none_or(|offer| offer.serial != serial) {
                return;
            }
            let Some(transfer) = bytes.and_then(|b| state.dnd().core.decode(format, &b)) else {
                return;
            };
            state.dnd().peek = Some((serial, transfer.uris));
            let hover = state.dnd().hover;
            state.drop_hover(hover, &qh);
        });
    }

    /// Trash accepts only moves. Return whether the target can be highlighted.
    pub fn drop_prefer(&mut self, pos: (i32, i32), target: Option<usize>) -> bool {
        let Some(dnd) = self.dnd.as_mut() else {
            return false;
        };
        dnd.hover = Some(pos);
        let dnd = self.dnd.as_ref().expect("checked above");
        let Some(offer) = dnd.devices.iter().find_map(|d| drag_offer(d.inner())) else {
            return false;
        };
        let sources: &[String] = match (&dnd.source, &dnd.peek) {
            (Some(_), _) => self.dragged(),
            (None, Some((serial, uris))) if *serial == offer.serial => uris,
            _ => &[],
        };
        let entry = target.map(|i| &self.icons[i].entry);
        let (allowed, preferred, highlight) = if matches!(entry, Some(icon::Item::Trash)) {
            let valid = self.can_trash(sources);
            let action = if self.trash.is_some()
                && offer.source_actions.contains(DndAction::Move)
                && (sources.is_empty() || valid)
            {
                DndAction::Move
            } else {
                DndAction::empty()
            };
            (action, action, valid && !action.is_empty())
        } else {
            let dest = entry
                .and_then(icon::Item::file)
                .map_or(self.desktop.as_path(), |e| &e.path);
            let preferred = if dnd.arranging || fileops::same_filesystem(sources, dest) {
                DndAction::Move
            } else {
                DndAction::Copy
            };
            (DndAction::Copy | DndAction::Move, preferred, true)
        };
        if dnd.preferred != Some((allowed, preferred)) {
            offer.set_actions(allowed, preferred);
            println!("drop prefer={}", actions(preferred));
            self.dnd().preferred = Some((allowed, preferred));
        }
        highlight
    }
}

impl Dnd {
    /// Reads `pipe` to EOF through calloop, one read per wakeup, so it never blocks: the desktop's
    /// own `send_request` may write the same pipe in this loop. `done` gets the bytes, or `None`
    /// after a read error. Errors print `<prefix> error <e>`; false when the source is not inserted.
    fn read_all(
        &self,
        pipe: ReadPipe,
        prefix: &'static str,
        done: impl FnOnce(&mut State, Option<Vec<u8>>) + 'static,
    ) -> bool {
        let mut bytes = Vec::new();
        let mut done = Some(done);
        let inserted = self
            .loop_handle
            .insert_source(pipe, move |(), file, state| {
                let mut buf = [0; 4096];
                let read = match (&**file).read(&mut buf) {
                    Ok(0) => Some(std::mem::take(&mut bytes)),
                    Ok(n) => {
                        bytes.extend_from_slice(&buf[..n]);
                        return PostAction::Continue;
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => return PostAction::Continue,
                    Err(e) => {
                        eprintln!("{prefix} error {e}");
                        None
                    }
                };
                if let Some(done) = done.take() {
                    done(state, read);
                }
                PostAction::Remove
            });
        if let Err(e) = inserted {
            eprintln!("{prefix} error {}", e.error);
            return false;
        }
        true
    }

    fn device(&self, seat: &WlSeat) -> Option<&DataDevice> {
        self.devices.iter().find(|d| d.data().seat() == seat)
    }
}

impl State {
    /// SCTK 0.21.1 calls `selection` only for a new offer: after each dispatch, a device whose
    /// offer is gone had its selection cleared.
    pub fn selection_cleared(&mut self) {
        let Some(dnd) = self.dnd.as_mut() else {
            return;
        };
        dnd.offered.retain(|device| {
            let data = device.data::<DataDeviceData>();
            let kept = data.is_some_and(|d| d.selection_offer().is_some());
            if !kept {
                println!("clipboard offer none");
            }
            kept
        });
    }

    /// What a paste on `seat` would read; `None` without a data device, a selection or a
    /// pasteable format (the menu then has no Paste).
    pub fn paste_offer(&self, seat: &WlSeat) -> Option<PasteSource> {
        let dnd = self.dnd.as_ref()?;
        let offer = dnd.device(seat)?.data().selection_offer()?;
        paste_source(
            &dnd.clipboard_formats,
            &offer.with_mime_types(<[String]>::to_vec),
        )
    }

    /// Ctrl+V or the menu's Paste: reads the selection of `seat` (`paste_source`). Files go into
    /// the desktop folder, and after a cut paste the selection is cleared with `serial`; an image
    /// becomes a new file `image.<ext>` near `at` (the menu's position), ready to rename.
    pub fn paste(
        &mut self,
        seat: &WlSeat,
        serial: u32,
        at: Option<(i32, i32)>,
        qh: &QueueHandle<State>,
    ) {
        let dnd = self.dnd();
        let Some(device) = dnd.device(seat) else {
            eprintln!("paste error no data device");
            return;
        };
        let Some(offer) = device.data().selection_offer() else {
            println!("paste none");
            return;
        };
        let mimes = offer.with_mime_types(<[String]>::to_vec);
        let mime = match paste_source(&dnd.clipboard_formats, &mimes) {
            Some(PasteSource::Files(mime)) => mime,
            Some(PasteSource::Image { mime, ext }) => {
                println!("paste mime={mime}");
                let pipe = match offer.receive(mime.into()) {
                    Ok(pipe) => pipe,
                    Err(e) => return eprintln!("paste error {e}"),
                };
                let qh = qh.clone();
                dnd.read_all(pipe, "paste", move |state, bytes| {
                    if let Some(bytes) = bytes {
                        state.paste_image(&bytes, mime, ext, at, &qh);
                    }
                });
                return;
            }
            None => return println!("paste reject mimes={}", mimes.join(",")),
        };
        println!("paste mime={mime}");
        let pipe = match offer.receive(mime.into()) {
            Ok(pipe) => pipe,
            Err(e) => {
                eprintln!("paste error {e}");
                return;
            }
        };
        let device = device.inner().clone();
        dnd.read_all(pipe, "paste", move |state, bytes| {
            let Some(bytes) = bytes else {
                return;
            };
            let formats = &state.dnd().clipboard_formats;
            let Some(transfer) = formats.get(mime).and_then(|f| f.decode(&bytes)) else {
                eprintln!("paste error undecodable mime={mime}");
                return;
            };
            state.paste_files(&transfer);
            if transfer.intent == Some(Intent::Cut) {
                device.set_selection(None, serial);
                println!("paste clear");
            }
        });
    }
}

/// What a paste reads from a selection offer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PasteSource {
    /// Entries in a clipboard file format (`Registry::clipboard`).
    Files(&'static str),
    /// An image, saved as a new file with this extension.
    Image {
        mime: &'static str,
        ext: &'static str,
    },
}

/// Image MIME types a paste saves, in order of preference (lossless PNG first), with their file
/// extensions.
const PASTE_IMAGES: [(&str, &str); 8] = [
    ("image/png", "png"),
    ("image/webp", "webp"),
    ("image/jpeg", "jpg"),
    ("image/gif", "gif"),
    ("image/avif", "avif"),
    ("image/bmp", "bmp"),
    ("image/tiff", "tiff"),
    ("image/svg+xml", "svg"),
];

/// Files copied in a file manager (`x-special/gnome-copied-files`) win; else an image (a
/// browser's or a screenshot tool's copy, which may also offer a URI list of its web address);
/// else the first known file format.
pub fn paste_source(formats: &Registry, offered: &[String]) -> Option<PasteSource> {
    let known = formats.known(offered);
    let gnome = GnomeCopiedFiles.mime();
    if known.contains(&gnome) {
        return Some(PasteSource::Files(gnome));
    }
    let image = PASTE_IMAGES
        .iter()
        .find(|(mime, _)| offered.iter().any(|o| o == mime));
    match (image, known.first()) {
        (Some(&(mime, ext)), _) => Some(PasteSource::Image { mime, ext }),
        (None, Some(&mime)) => Some(PasteSource::Files(mime)),
        (None, None) => None,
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
        if self.dnd().core.selected_action(action) {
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
        let dnd = self.dnd.as_mut().expect("seat is bound");
        match capability {
            Capability::Pointer => match dnd.seat_state.get_pointer_with_theme::<_, ()>(
                qh,
                &seat,
                self.shm.wl_shm(),
                self.compositor_state.create_surface(qh),
                ThemeSpec::default(),
            ) {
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
                self.modifiers = Default::default();
            }
            _ => {}
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: WlSeat) {
        let dnd = self.dnd();
        dnd.devices.retain(|d| d.data().seat() != &seat);
        dnd.release_pointers(&seat);
        dnd.release_keyboards(&seat);
        self.modifiers = Default::default();
    }
}

pub fn pointer_seat(pointer: &WlPointer) -> Option<&WlSeat> {
    pointer.data::<PointerData<()>>().map(PointerData::seat)
}

impl Dnd {
    fn release_pointers(&mut self, seat: &WlSeat) {
        self.pointers
            .retain(|pointer| pointer_seat(pointer.pointer()) != Some(seat));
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
        conn: &Connection,
        qh: &QueueHandle<Self>,
        pointer: &WlPointer,
        events: &[PointerEvent],
    ) {
        for event in events {
            // A drag or another client may have left its cursor on the seat.
            if let PointerEventKind::Enter { .. } = event.kind
                && let Some(themed) = self.dnd().pointers.iter().find(|p| p.pointer() == pointer)
                && let Err(e) = themed.set_cursor(conn, CursorIcon::Default)
            {
                eprintln!("warning: default cursor: {e}");
            }
            if self.menu_pointer(pointer, event, qh) {
                continue;
            }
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
                    if let Some(i) = hit.filter(|_| self.modifiers.ctrl) {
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
                    let uris = drag_uris(
                        self.icons.iter().map(|i| (i.uri.as_str(), i.selected())),
                        &press.uri,
                    );
                    let icon = self
                        .icons
                        .iter()
                        .find(|i| {
                            i.surface == press.surface || i.label.as_ref() == Some(&press.surface)
                        })
                        .map(|i| {
                            let (x, y) = press.position;
                            let (x, y) = self.layer_pos(&press.surface, x, y);
                            let hotspot = (x - i.position.0, y - i.position.1);
                            let surface = self.compositor_state.create_surface(qh);
                            // The raster is drawn at the output scale.
                            let viewport = self.viewporter.as_ref().map(|viewporter| {
                                let viewport = viewporter.get_viewport(&surface, qh, ());
                                let size = icon::SIZE as i32;
                                viewport.set_destination(size, size);
                                viewport
                            });
                            (DragIcon { surface, viewport }, i.buffer.clone(), hotspot)
                        });
                    let arranging = self
                        .icons
                        .iter()
                        .any(|i| i.entry.file().is_none() && uris.contains(&i.uri));
                    self.dnd()
                        .start_drag(qh, pointer, press, uris, icon, arranging);
                }
                _ => {}
            }
        }
    }
}

/// The URIs a drag from `pressed` carries: `icons` is `(uri, selected)` in icon order. The selected
/// ones when `pressed` is one of them, else only `pressed` (a watch sync removed it).
pub fn drag_uris<'a>(
    icons: impl IntoIterator<Item = (&'a str, bool)>,
    pressed: &str,
) -> Vec<String> {
    let selected: Vec<&str> = icons
        .into_iter()
        .filter(|(_, selected)| *selected)
        .map(|(uri, _)| uri)
        .collect();
    if selected.contains(&pressed) {
        selected.into_iter().map(String::from).collect()
    } else {
        vec![pressed.to_string()]
    }
}

impl Dnd {
    /// `icon` is the drag icon surface, its buffer and the hotspot within it.
    fn start_drag(
        &mut self,
        qh: &QueueHandle<State>,
        pointer: &WlPointer,
        press: Press,
        uris: Vec<String>,
        icon: Option<(DragIcon, WlBuffer, (i32, i32))>,
        arranging: bool,
    ) {
        let device = self
            .devices
            .iter()
            .find(|d| Some(d.data().seat()) == pointer_seat(pointer));
        let Some(device) = device.filter(|_| self.source.is_none()) else {
            if let Some((icon, _, _)) = icon {
                icon.destroy();
            }
            return;
        };
        // The actions are set only here: `DragSource::set_actions` sends the request twice.
        self.arranging = arranging;
        let (formats, actions) = if arranging {
            (vec![machine::ICONS], DndAction::Move)
        } else {
            (
                self.core.registry().mimes(),
                DndAction::Copy | DndAction::Move,
            )
        };
        let source = self
            .manager
            .create_drag_and_drop_source(qh, formats, actions);
        // The origin must be the pressed surface: it holds the implicit grab.
        source.start_drag(
            device,
            &press.surface,
            icon.as_ref().map(|(icon, _, _)| &icon.surface),
            press.serial,
        );
        let surface = icon.map(|(icon, buffer, (hx, hy))| {
            let surface = &icon.surface;
            // The icon's top-left corner sits at the hotspot: shift it to keep the grab point.
            if surface.version() >= 5 {
                surface.offset(-hx, -hy);
                surface.attach(Some(&buffer), 0, 0);
            } else {
                // A non-zero attach offset is a protocol error from version 5.
                surface.attach(Some(&buffer), -hx, -hy);
            }
            surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
            surface.commit();
            println!("dnd source start uris={} icon={hx},{hy}", uris.len());
            icon
        });
        if surface.is_none() {
            println!("dnd source start uris={} icon=none", uris.len());
        }
        for uri in &uris {
            println!("dnd source uri={uri}");
        }
        let transfer = Transfer { uris, intent: None };
        self.source = Some((source, transfer, surface));
        self.anchor = Some(press.uri);
    }

    /// Sets the selection of `seat`; `serial` is a key press or button release serial (wlroots
    /// rejects a serial it never gave the client).
    fn set_clipboard(
        &mut self,
        qh: &QueueHandle<State>,
        seat: &WlSeat,
        serial: u32,
        transfer: Transfer,
    ) {
        let Some(device) = self.device(seat) else {
            eprintln!("clipboard error no data device");
            return;
        };
        let source = self
            .manager
            .create_copy_paste_source(qh, self.clipboard_formats.mimes());
        source.set_selection(device, serial);
        let intent = match transfer.intent {
            Some(Intent::Cut) => "cut",
            _ => "copy",
        };
        println!("clipboard set intent={intent} uris={}", transfer.uris.len());
        for uri in &transfer.uris {
            println!("clipboard uri={uri}");
        }
        self.clipboard = Some((source, transfer));
    }

    /// Ends the outgoing drag: destroys its source and drag icon surface.
    fn end_source(&mut self) {
        self.arranging = false;
        if let Some((_, _, Some(icon))) = self.source.take() {
            icon.destroy();
        }
    }
}

/// The drag icon surface; its viewport shows the raster at the logical icon size.
pub struct DragIcon {
    surface: WlSurface,
    viewport: Option<WpViewport>,
}

impl DragIcon {
    fn destroy(self) {
        if let Some(viewport) = self.viewport {
            viewport.destroy();
        }
        self.surface.destroy();
    }
}

impl State {
    /// Ctrl+C or Ctrl+X (or the menu's Copy or Cut): the selected icons' URIs, in icon order,
    /// become the selection. With nothing selected the current clipboard stays.
    pub fn clipboard_set(
        &mut self,
        intent: Intent,
        seat: &WlSeat,
        serial: u32,
        qh: &QueueHandle<State>,
    ) {
        let uris: Vec<String> = (self.icons.iter())
            .filter(|icon| icon.selected() && icon.entry.file().is_some())
            .map(|icon| icon.uri.clone())
            .collect();
        if uris.is_empty() {
            println!("clipboard skip selected=0");
            return;
        }
        let transfer = Transfer {
            uris,
            intent: Some(intent),
        };
        self.dnd().set_clipboard(qh, seat, serial, transfer);
    }
}

/// Writes `bytes[*written..]` to `out`: `Ok(true)` when all are written, `Ok(false)` when the write
/// would block.
fn write_some(mut out: impl Write, bytes: &[u8], written: &mut usize) -> std::io::Result<bool> {
    while *written < bytes.len() {
        match out.write(&bytes[*written..]) {
            Ok(0) => return Err(ErrorKind::WriteZero.into()),
            Ok(n) => *written += n,
            Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(false),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(true)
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
        source: &WlDataSource,
        mime: String,
        fd: WritePipe,
    ) {
        let dnd = self.dnd();
        let clipboard = dnd.clipboard.as_ref().filter(|(s, _)| s.inner() == source);
        let drag = dnd
            .source
            .as_ref()
            .filter(|(s, _, _)| !dnd.arranging && s.inner() == source);
        let (prefix, registry, transfer) = match (clipboard, drag) {
            (Some((_, transfer)), _) => ("clipboard", &dnd.clipboard_formats, transfer),
            (None, Some((_, transfer, _))) => ("dnd source", dnd.core.registry(), transfer),
            (None, None) => return,
        };
        println!("{prefix} send mime={mime}");
        // An unknown MIME writes nothing and closes the pipe.
        let Some(format) = registry.get(&mime) else {
            return;
        };
        let bytes = format.encode(transfer);
        if let Err(e) = fcntl_setfl(&fd, OFlags::NONBLOCK) {
            eprintln!("{prefix} error {e}");
            return;
        }
        // The closure owns `bytes`: the write may outlive the source.
        let mut written = 0;
        let inserted = dnd.loop_handle.insert_source(fd, move |(), file, _| {
            match write_some(&**file, &bytes, &mut written) {
                Ok(true) => PostAction::Remove,
                Ok(false) => PostAction::Continue,
                Err(e) => {
                    eprintln!("{prefix} error {e}");
                    PostAction::Remove
                }
            }
        });
        if let Err(e) = inserted {
            eprintln!("{prefix} error {}", e.error);
        }
    }

    fn cancelled(&mut self, _: &Connection, qh: &QueueHandle<Self>, source: &WlDataSource) {
        let dnd = self.dnd();
        // A cancel of an older clipboard source prints nothing: the desktop replaced it itself.
        if dnd
            .clipboard
            .as_ref()
            .is_some_and(|(s, _)| s.inner() == source)
        {
            println!("clipboard cancelled");
            dnd.clipboard = None;
            return;
        }
        // Sway 1.12 also sends `cancelled` after `dnd_finished`, when the source is already gone.
        if dnd
            .source
            .as_ref()
            .is_some_and(|(s, _, _)| s.inner() == source)
        {
            println!("dnd source cancelled");
            dnd.end_source();
            let event = dnd.core.source_cancelled();
            self.dnd_event(event, qh);
        }
    }

    fn dnd_dropped(&mut self, _: &Connection, qh: &QueueHandle<Self>, _: &WlDataSource) {
        println!("dnd source dropped");
        let event = self.dnd().core.source_dropped();
        self.dnd_event(event, qh);
    }

    fn dnd_finished(&mut self, _: &Connection, qh: &QueueHandle<Self>, _: &WlDataSource) {
        println!("dnd source finished");
        let dnd = self.dnd();
        dnd.end_source();
        let event = dnd.core.source_finished();
        self.dnd_event(event, qh);
    }

    fn action(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &WlDataSource,
        action: DndAction,
    ) {
        if self.dnd().core.source_action(action) {
            println!("dnd source action={}", actions(action));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
    fn drag_uris_selection_or_pressed() {
        let icons = [("a", true), ("b", false), ("c", true)];
        assert_eq!(drag_uris(icons, "c"), ["a", "c"]);
        assert_eq!(drag_uris(icons, "b"), ["b"]);
        assert_eq!(drag_uris([], "x"), ["x"]);
        assert_eq!(drag_uris([("a", true)], "a"), ["a"]);
    }

    #[test]
    fn write_some_nonblocking_pipe() {
        let (mut reader, writer) = std::io::pipe().unwrap();
        fcntl_setfl(&writer, OFlags::NONBLOCK).unwrap();
        let bytes: Vec<u8> = (0..1 << 20).map(|i| (i % 251) as u8).collect();
        let mut written = 0;
        assert!(!write_some(&writer, &bytes, &mut written).unwrap());
        assert!(0 < written && written < bytes.len());
        let read = std::thread::spawn(move || {
            let mut out = Vec::new();
            reader.read_to_end(&mut out).unwrap();
            out
        });
        while !write_some(&writer, &bytes, &mut written).unwrap() {
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        drop(writer);
        assert!(read.join().unwrap() == bytes);

        let (reader, writer) = std::io::pipe().unwrap();
        drop(reader);
        let e = write_some(&writer, b"x", &mut 0).unwrap_err();
        assert_eq!(e.kind(), ErrorKind::BrokenPipe);
    }

    #[test]
    fn actions_none() {
        assert_eq!(actions(DndAction::empty()), "none");
    }

    #[test]
    fn paste_source_files_image_or_none() {
        let known = Registry::clipboard();
        let offer = |mimes: &[&str]| mimes.iter().map(|m| m.to_string()).collect::<Vec<_>>();
        let gnome = "x-special/gnome-copied-files";
        // Files copied in a file manager.
        assert_eq!(
            paste_source(&known, &offer(&[gnome, "text/uri-list"])),
            Some(PasteSource::Files(gnome))
        );
        assert_eq!(
            paste_source(&known, &offer(&["text/uri-list"])),
            Some(PasteSource::Files("text/uri-list"))
        );
        // An image copied in a browser or a screenshot tool: PNG first.
        let browser = offer(&["text/html", "image/jpeg", "image/png", "text/uri-list"]);
        assert_eq!(
            paste_source(&known, &browser),
            Some(PasteSource::Image {
                mime: "image/png",
                ext: "png"
            })
        );
        assert_eq!(
            paste_source(&known, &offer(&["image/jpeg"])),
            Some(PasteSource::Image {
                mime: "image/jpeg",
                ext: "jpg"
            })
        );
        // The GNOME file format wins over an image a file manager may add.
        assert_eq!(
            paste_source(&known, &offer(&[gnome, "image/png"])),
            Some(PasteSource::Files(gnome))
        );
        assert_eq!(
            paste_source(&known, &offer(&["text/plain", "image/x-unknown"])),
            None
        );
        assert_eq!(paste_source(&known, &[]), None);
    }
}
