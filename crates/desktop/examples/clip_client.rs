//! Smoke-test clipboard client over `zwlr_data_control_manager_v1`, with no surface: data-control
//! needs no focus and no serial, so it reads and sets the selection while the desktop keeps focus.
//! Get: `clip_client --get <mime>...` waits for the first `selection` event and prints
//! `client clip mimes=<m1>,<m2>,…` (offer order) or `client clip none`, then reads each given MIME
//! that is offered: `client clip mime=<mime> data=<data>` (CR as `\r`, LF as `\n`), else
//! `client clip mime=<mime> missing`. Exit: 0 after all reads, 1 on a missing MIME or a read error.
//! Set: `clip_client --set <mime> <text> <hold_ms>` sets the selection to `<text>` (`\r` and `\n`
//! escapes as CR and LF) with one MIME type, serves each `send` for `hold_ms` and prints
//! `client clip sent mime=<mime>` and `client clip cancelled`. Exit: 0 after the hold.
//! Exit 2 on a setup error.

use std::{
    error::Error,
    io::{Read, Write},
    os::fd::AsFd,
    process::ExitCode,
    time::{Duration, Instant},
};

use calloop::EventLoop;
use smithay_client_toolkit::reexports::{
    calloop_wayland_source::WaylandSource,
    client::{
        Connection, Dispatch, QueueHandle, delegate_noop, event_created_child,
        globals::{GlobalListContents, registry_queue_init},
        protocol::{wl_registry::WlRegistry, wl_seat::WlSeat},
    },
    protocols_wlr::data_control::v1::client::{
        zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1},
        zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
        zwlr_data_control_offer_v1::{self, ZwlrDataControlOfferV1},
        zwlr_data_control_source_v1::{self, ZwlrDataControlSourceV1},
    },
};

#[derive(Default)]
struct Clip {
    /// Every offer with its MIME types in offer order.
    offers: Vec<(ZwlrDataControlOfferV1, Vec<String>)>,
    /// The first `selection` event: `Some(None)` when the selection is empty.
    selection: Option<Option<ZwlrDataControlOfferV1>>,
    /// Set mode: the MIME type and the data the source serves.
    serve: Option<(String, Vec<u8>)>,
}

fn escape(data: &[u8]) -> String {
    String::from_utf8_lossy(data)
        .replace('\r', "\\r")
        .replace('\n', "\\n")
}

fn unescape(text: &str) -> String {
    text.replace("\\r", "\r").replace("\\n", "\n")
}

fn main() -> Result<ExitCode, Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let set = match args.as_slice() {
        [flag, mime, text, hold] if flag == "--set" => {
            let Ok(hold) = hold.parse::<u64>() else {
                return usage();
            };
            Some((mime.clone(), unescape(text).into_bytes(), hold))
        }
        [flag, ..] if flag == "--get" => None,
        _ => return usage(),
    };
    let conn = Connection::connect_to_env()?;
    let (globals, queue) = registry_queue_init::<Clip>(&conn)?;
    let qh = queue.handle();
    let Ok(seat) = globals.bind::<WlSeat, _, _>(&qh, 1..=1, ()) else {
        eprintln!("client: missing wl_seat");
        return Ok(ExitCode::from(2));
    };
    let Ok(manager) = globals.bind::<ZwlrDataControlManagerV1, _, _>(&qh, 1..=2, ()) else {
        eprintln!("client: missing zwlr_data_control_manager_v1");
        return Ok(ExitCode::from(2));
    };
    let device = manager.get_data_device(&seat, &qh, ());
    let mut clip = Clip::default();
    let mut event_loop: EventLoop<Clip> = EventLoop::try_new()?;
    WaylandSource::new(conn.clone(), queue).insert(event_loop.handle())?;

    if let Some((mime, data, hold)) = set {
        let source = manager.create_data_source(&qh, ());
        source.offer(mime.clone());
        device.set_selection(Some(&source));
        conn.flush()?;
        println!("client clip set mime={mime}");
        clip.serve = Some((mime, data));
        let end = Instant::now() + Duration::from_millis(hold);
        while let Some(left) = end.checked_duration_since(Instant::now()) {
            event_loop.dispatch(left, &mut clip)?;
        }
        return Ok(ExitCode::SUCCESS);
    }

    while clip.selection.is_none() {
        event_loop.dispatch(None, &mut clip)?;
    }
    let offered = clip.selection.take().flatten().and_then(|offer| {
        let mimes = clip.offers.iter().find(|(o, _)| *o == offer)?.1.clone();
        Some((offer, mimes))
    });
    match &offered {
        Some((_, mimes)) => println!("client clip mimes={}", mimes.join(",")),
        None => println!("client clip none"),
    }
    let mut failed = false;
    for mime in &args[1..] {
        let Some((offer, _)) = offered.as_ref().filter(|(_, m)| m.contains(mime)) else {
            println!("client clip mime={mime} missing");
            failed = true;
            continue;
        };
        let (mut reader, writer) = std::io::pipe()?;
        offer.receive(mime.clone(), writer.as_fd());
        conn.flush()?;
        drop(writer);
        let mut data = Vec::new();
        match reader.read_to_end(&mut data) {
            Ok(_) => println!("client clip mime={mime} data={}", escape(&data)),
            Err(e) => {
                eprintln!("client: read {mime}: {e}");
                failed = true;
            }
        }
    }
    Ok(ExitCode::from(failed as u8))
}

fn usage() -> Result<ExitCode, Box<dyn Error>> {
    eprintln!("usage: clip_client --get <mime>...");
    eprintln!("       clip_client --set <mime> <text> <hold_ms>");
    Ok(ExitCode::from(2))
}

delegate_noop!(Clip: ignore WlSeat);
delegate_noop!(Clip: ZwlrDataControlManagerV1);

impl Dispatch<WlRegistry, GlobalListContents> for Clip {
    fn event(
        _: &mut Clip,
        _: &WlRegistry,
        _: <WlRegistry as smithay_client_toolkit::reexports::client::Proxy>::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Clip>,
    ) {
    }
}

impl Dispatch<ZwlrDataControlDeviceV1, ()> for Clip {
    fn event(
        clip: &mut Clip,
        _: &ZwlrDataControlDeviceV1,
        event: zwlr_data_control_device_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Clip>,
    ) {
        match event {
            zwlr_data_control_device_v1::Event::DataOffer { id } => {
                clip.offers.push((id, Vec::new()))
            }
            zwlr_data_control_device_v1::Event::Selection { id } if clip.selection.is_none() => {
                clip.selection = Some(id)
            }
            _ => {}
        }
    }

    event_created_child!(Clip, ZwlrDataControlDeviceV1, [
        zwlr_data_control_device_v1::EVT_DATA_OFFER_OPCODE => (ZwlrDataControlOfferV1, ()),
    ]);
}

impl Dispatch<ZwlrDataControlOfferV1, ()> for Clip {
    fn event(
        clip: &mut Clip,
        offer: &ZwlrDataControlOfferV1,
        event: zwlr_data_control_offer_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Clip>,
    ) {
        if let zwlr_data_control_offer_v1::Event::Offer { mime_type } = event
            && let Some((_, mimes)) = clip.offers.iter_mut().find(|(o, _)| o == offer)
        {
            mimes.push(mime_type);
        }
    }
}

impl Dispatch<ZwlrDataControlSourceV1, ()> for Clip {
    fn event(
        clip: &mut Clip,
        _: &ZwlrDataControlSourceV1,
        event: zwlr_data_control_source_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Clip>,
    ) {
        match event {
            zwlr_data_control_source_v1::Event::Send { mime_type, fd } => {
                let Some((mime, data)) = &clip.serve else {
                    return;
                };
                // Small data: a blocking write; dropping the fd closes the pipe.
                if mime_type == *mime && std::fs::File::from(fd).write_all(data).is_ok() {
                    println!("client clip sent mime={mime}");
                }
            }
            zwlr_data_control_source_v1::Event::Cancelled => println!("client clip cancelled"),
            _ => {}
        }
    }
}
