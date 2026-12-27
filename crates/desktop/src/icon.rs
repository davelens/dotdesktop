//! Spike: one solid test icon subsurface that is the source of an outgoing drag. The M1 icon
//! grid replaces it.

use std::error::Error;

use smithay_client_toolkit::{
    compositor::CompositorState,
    reexports::client::{
        QueueHandle,
        globals::GlobalList,
        protocol::{wl_buffer::WlBuffer, wl_subsurface::WlSubsurface, wl_surface::WlSurface},
    },
    shm::Shm,
    subcompositor::SubcompositorState,
};

use crate::{State, solid_shm_buffer};

const X: i32 = 96;
const Y: i32 = 96;
const SIZE: u32 = 64;
const COLOR: u32 = 0xFF35_84E4;

pub struct TestIcon {
    pub surface: WlSurface,
    _subsurface: WlSubsurface,
    _buffer: WlBuffer,
    pub uri: String,
}

impl TestIcon {
    pub fn new(
        compositor: &CompositorState,
        globals: &GlobalList,
        shm: &Shm,
        parent: &WlSurface,
        uri: String,
        qh: &QueueHandle<State>,
    ) -> Result<TestIcon, Box<dyn Error>> {
        let subcompositor =
            SubcompositorState::bind(compositor.wl_compositor().clone(), globals, qh)?;
        let (subsurface, surface) = subcompositor.create_subsurface(parent.clone(), qh);
        subsurface.set_position(X, Y);
        let buffer = solid_shm_buffer(shm, SIZE, SIZE, COLOR, qh)?;
        surface.attach(Some(&buffer), 0, 0);
        surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
        // Sync mode: the parent's next commit shows it.
        surface.commit();
        println!("icon x={X} y={Y} size={SIZE} uri={uri}");
        Ok(TestIcon {
            surface,
            _subsurface: subsurface,
            _buffer: buffer,
            uri,
        })
    }
}
