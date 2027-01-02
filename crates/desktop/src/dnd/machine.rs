//! The dnd core of RUST.md "Layers": raw data-device input in, `DndEvent`s out. It holds the
//! format registry and the drag state, and touches no Wayland object and no file. `own` marks an
//! offer and a drop of the desktop's own drag.

use fileops::{Registry, Transfer};
use smithay_client_toolkit::reexports::client::protocol::wl_data_device_manager::DndAction;

/// Local arrangement has no data payload and cannot be accepted as a file transfer.
pub const ICONS: &str = "application/x-dotdesktop-icons";

#[derive(Debug, PartialEq)]
pub enum DndEvent {
    /// `formats`: the known formats of the offer, empty for a rejected offer.
    Enter {
        formats: Vec<&'static str>,
        actions: DndAction,
        pos: (i32, i32),
    },
    /// A motion of an accepted incoming drag, layer-surface coordinates.
    Motion {
        pos: (i32, i32),
    },
    /// A leave without a drop.
    Leave,
    /// `own`: a drop of the desktop's own drag.
    Drop {
        transfer: Transfer,
        action: DndAction,
        pos: (i32, i32),
        own: bool,
    },
    SourceDropped {
        action: DndAction,
    },
    SourceFinished {
        action: DndAction,
    },
    SourceCancelled,
}

/// An accepted drop whose data is still being read; it moves into the pipe reader, so a new drag
/// that enters during a slow read cannot mix with it.
#[derive(Debug)]
pub struct Dropped {
    pub mime: &'static str,
    action: DndAction,
    pos: (i32, i32),
    own: bool,
}

/// No position: `motion` and `drop` get their own.
struct Incoming {
    format: Option<&'static str>,
    action: DndAction,
    own: bool,
}

pub struct Core {
    registry: Registry,
    incoming: Option<Incoming>,
    source_action: DndAction,
}

impl Core {
    pub fn new(registry: Registry) -> Core {
        Core {
            registry,
            incoming: None,
            source_action: DndAction::empty(),
        }
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// The format to accept (`None`: reject) and the `Enter` event.
    pub fn enter(
        &mut self,
        mimes: &[String],
        source_actions: DndAction,
        pos: (i32, i32),
        own: bool,
    ) -> (Option<&'static str>, DndEvent) {
        let formats = if own && mimes.iter().any(|mime| mime == ICONS) {
            vec![ICONS]
        } else {
            self.registry.known(mimes)
        };
        let format = formats.first().copied();
        self.incoming = Some(Incoming {
            format,
            action: DndAction::empty(),
            own,
        });
        let event = DndEvent::Enter {
            formats,
            actions: source_actions,
            pos,
        };
        (format, event)
    }

    /// `true` only when there is an incoming drag and the action changed.
    pub fn selected_action(&mut self, action: DndAction) -> bool {
        match &mut self.incoming {
            Some(incoming) if incoming.action != action => {
                incoming.action = action;
                true
            }
            _ => false,
        }
    }

    /// `None` without an incoming drag with an accepted format.
    pub fn motion(&self, pos: (i32, i32)) -> Option<DndEvent> {
        self.incoming
            .as_ref()
            .and_then(|incoming| incoming.format)
            .map(|_| DndEvent::Motion { pos })
    }

    pub fn leave(&mut self) -> Option<DndEvent> {
        self.incoming.take().map(|_| DndEvent::Leave)
    }

    pub fn drop(&mut self, pos: (i32, i32)) -> Option<Dropped> {
        let incoming = self.incoming.take()?;
        Some(Dropped {
            mime: incoming.format?,
            action: incoming.action,
            pos,
            own: incoming.own,
        })
    }

    /// The transfer in `bytes` of an accepted `mime`; `None` when they do not decode.
    pub fn decode(&self, mime: &str, bytes: &[u8]) -> Option<Transfer> {
        self.registry.get(mime)?.decode(bytes)
    }

    pub fn received(&self, dropped: Dropped, bytes: &[u8]) -> Option<DndEvent> {
        Some(DndEvent::Drop {
            transfer: self.registry.get(dropped.mime)?.decode(bytes)?,
            action: dropped.action,
            pos: dropped.pos,
            own: dropped.own,
        })
    }

    /// `true` when the action changed.
    pub fn source_action(&mut self, action: DndAction) -> bool {
        let changed = self.source_action != action;
        self.source_action = action;
        changed
    }

    pub fn source_dropped(&self) -> DndEvent {
        DndEvent::SourceDropped {
            action: self.source_action,
        }
    }

    pub fn source_finished(&mut self) -> DndEvent {
        let action = std::mem::replace(&mut self.source_action, DndAction::empty());
        DndEvent::SourceFinished { action }
    }

    pub fn source_cancelled(&mut self) -> DndEvent {
        self.source_action = DndAction::empty();
        DndEvent::SourceCancelled
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mimes(m: &[&str]) -> Vec<String> {
        m.iter().map(|s| s.to_string()).collect()
    }

    fn core() -> Core {
        Core::new(Registry::default())
    }

    const NAUTILUS: &[&str] = &[
        "application/x-gtk-local-dnd",
        "text/plain;charset=utf-8",
        "text/uri-list",
    ];

    #[test]
    fn only_own_drag_can_arrange_system_icons() {
        let formats = mimes(&[super::ICONS]);
        for own in [false, true] {
            let mut core = core();
            let (format, _) = core.enter(&formats, DndAction::Move, (0, 0), own);
            assert_eq!(format, own.then_some(super::ICONS));
            assert_eq!(core.drop((0, 0)).is_some(), own);
        }
    }

    #[test]
    fn enter_accepts_known_format() {
        let all = DndAction::Copy | DndAction::Move | DndAction::Ask;
        assert_eq!(
            core().enter(&mimes(NAUTILUS), all, (10, 20), false),
            (
                Some("text/uri-list"),
                DndEvent::Enter {
                    formats: vec!["text/uri-list"],
                    actions: all,
                    pos: (10, 20)
                }
            )
        );
    }

    #[test]
    fn enter_rejects_unknown_formats() {
        assert_eq!(
            core().enter(&mimes(&["text/plain"]), DndAction::Copy, (1, 2), false),
            (
                None,
                DndEvent::Enter {
                    formats: vec![],
                    actions: DndAction::Copy,
                    pos: (1, 2)
                }
            )
        );
    }

    #[test]
    fn drop_decodes_accepted_format() {
        let mut c = core();
        c.enter(&mimes(NAUTILUS), DndAction::Copy, (10, 20), false);
        c.selected_action(DndAction::Copy);
        let dropped = c.drop((640, 360)).unwrap();
        assert_eq!(c.leave(), None);
        assert_eq!(
            c.received(dropped, b"file:///a\r\nfile:///b\r\n"),
            Some(DndEvent::Drop {
                transfer: Transfer {
                    uris: vec!["file:///a".into(), "file:///b".into()],
                    intent: None,
                },
                action: DndAction::Copy,
                pos: (640, 360),
                own: false
            })
        );
    }

    #[test]
    fn own_drop_keeps_flag() {
        let mut c = core();
        let actions = DndAction::Copy | DndAction::Move;
        c.enter(&mimes(NAUTILUS), actions, (1, 2), true);
        c.selected_action(DndAction::Move);
        let dropped = c.drop((5, 6)).unwrap();
        let drop = |own| {
            Some(DndEvent::Drop {
                transfer: Transfer {
                    uris: vec!["file:///a".into()],
                    intent: None,
                },
                action: DndAction::Move,
                pos: (5, 6),
                own,
            })
        };
        assert_eq!(c.received(dropped, b"file:///a\r\n"), drop(true));
        c.enter(&mimes(NAUTILUS), actions, (1, 2), false);
        c.selected_action(DndAction::Move);
        let dropped = c.drop((5, 6)).unwrap();
        assert_eq!(c.received(dropped, b"file:///a\r\n"), drop(false));
    }

    #[test]
    fn motion_only_for_accepted_offer() {
        let mut c = core();
        assert_eq!(c.motion((5, 6)), None);
        c.enter(&mimes(&["text/plain"]), DndAction::Copy, (1, 2), false);
        assert_eq!(c.motion((5, 6)), None);
        c.enter(&mimes(NAUTILUS), DndAction::Copy, (1, 2), false);
        assert_eq!(c.motion((5, 6)), Some(DndEvent::Motion { pos: (5, 6) }));
        c.drop((0, 0));
        assert_eq!(c.motion((5, 6)), None);
    }

    #[test]
    fn leave_without_drop() {
        let mut c = core();
        c.enter(&mimes(NAUTILUS), DndAction::Copy, (10, 20), false);
        assert_eq!(c.leave(), Some(DndEvent::Leave));
        assert_eq!(c.leave(), None);
    }

    #[test]
    fn drop_without_accepted_format() {
        let mut c = core();
        assert!(c.drop((0, 0)).is_none());
        c.enter(&mimes(&["text/plain"]), DndAction::Copy, (10, 20), false);
        assert!(c.drop((0, 0)).is_none());
    }

    #[test]
    fn received_undecodable_body() {
        let mut c = core();
        for body in [&b"# only\r\n"[..], b"\xff"] {
            c.enter(&mimes(NAUTILUS), DndAction::Copy, (10, 20), false);
            let dropped = c.drop((0, 0)).unwrap();
            assert_eq!(c.received(dropped, body), None);
        }
    }

    #[test]
    fn selected_action_changes_only() {
        let mut c = core();
        assert!(!c.selected_action(DndAction::Copy));
        c.enter(&mimes(NAUTILUS), DndAction::Copy, (10, 20), false);
        assert!(c.selected_action(DndAction::Copy));
        assert!(!c.selected_action(DndAction::Copy));
        assert!(c.selected_action(DndAction::Move));
        c.enter(&mimes(NAUTILUS), DndAction::Copy, (10, 20), false);
        assert!(c.selected_action(DndAction::Move));
    }

    #[test]
    fn source_events() {
        let mut c = core();
        assert!(c.source_action(DndAction::Copy));
        assert!(!c.source_action(DndAction::Copy));
        assert_eq!(
            c.source_dropped(),
            DndEvent::SourceDropped {
                action: DndAction::Copy
            }
        );
        assert_eq!(
            c.source_finished(),
            DndEvent::SourceFinished {
                action: DndAction::Copy
            }
        );
        assert!(c.source_action(DndAction::Copy));
        assert_eq!(c.source_cancelled(), DndEvent::SourceCancelled);
        assert!(c.source_action(DndAction::Copy));
    }
}
