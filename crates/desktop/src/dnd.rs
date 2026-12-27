//! Drop target spike: logs incoming drags and reads `text/uri-list`. The dnd core replaces it in M3.

use std::io::{ErrorKind, Read};

use calloop::{LoopHandle, PostAction};
use smithay_client_toolkit::{
    data_device_manager::{
        DataDeviceManagerState,
        data_device::{DataDevice, DataDeviceData, DataDeviceHandler},
        data_offer::{DataOfferHandler, DragOffer},
    },
    reexports::client::{
        Connection, Proxy, QueueHandle,
        globals::{BindError, GlobalList},
        protocol::{
            wl_data_device::WlDataDevice, wl_data_device_manager::DndAction, wl_seat::WlSeat,
            wl_surface::WlSurface,
        },
    },
    seat::{Capability, SeatHandler, SeatState},
};

use crate::State;

const URI_LIST: &str = "text/uri-list";

pub struct Dnd {
    manager: DataDeviceManagerState,
    seat_state: SeatState,
    devices: Vec<DataDevice>,
    /// Last `selected_action` of the current drag, to log only changes.
    action: Option<DndAction>,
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
            action: None,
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

    fn new_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: WlSeat, _: Capability) {}

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: WlSeat,
        _: Capability,
    ) {
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, seat: WlSeat) {
        self.dnd().devices.retain(|d| d.data().seat() != &seat);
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
    fn actions_none() {
        assert_eq!(actions(DndAction::empty()), "none");
    }
}
