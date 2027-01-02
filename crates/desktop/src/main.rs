mod dnd;
mod drop;
mod icon;
mod keys;
mod label;
mod menu;
mod open;
mod platform;
mod positions;
mod raster;
mod rename;
mod select;
mod theme;
mod undo;

use std::{
    collections::{HashMap, HashSet},
    error::Error,
    fs,
    path::PathBuf,
    process::{Child, ExitCode},
};

use calloop::{
    EventLoop, Interest, Mode, PostAction,
    generic::Generic,
    signals::{Signal, Signals},
};
use platform::{BackgroundStrategy, Capabilities, Compositor, Quirks};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_registry,
    globals::ProvidesBoundGlobal,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop_wayland_source::WaylandSource,
        client::{
            Connection, Dispatch, Proxy, QueueHandle, delegate_noop,
            globals::registry_queue_init,
            protocol::{wl_buffer::WlBuffer, wl_output, wl_shm, wl_surface},
        },
        protocols::wp::{
            fractional_scale::v1::client::{
                wp_fractional_scale_manager_v1::WpFractionalScaleManagerV1,
                wp_fractional_scale_v1::{self, WpFractionalScaleV1},
            },
            single_pixel_buffer::v1::client::wp_single_pixel_buffer_manager_v1::WpSinglePixelBufferManagerV1,
            viewporter::client::{wp_viewport::WpViewport, wp_viewporter::WpViewporter},
        },
        protocols_wlr::layer_shell::v1::client::zwlr_layer_shell_v1::ZwlrLayerShellV1,
    },
    registry::{ProvidesRegistryState, RegistryHandler, RegistryState},
    seat::SeatState,
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
        xdg::XdgShell,
    },
    shm::{Shm, ShmHandler, raw::RawPool},
    subcompositor::SubcompositorState,
};
use theme::Theme;

fn main() -> Result<ExitCode, Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|arg| arg == "--version") {
        println!("dotdesktop {}", env!("CARGO_PKG_VERSION"));
        return Ok(ExitCode::SUCCESS);
    }
    let probe = args.iter().any(|arg| arg == "--probe");
    let path = args
        .iter()
        .position(|arg| arg == "--path")
        .map(|i| {
            args.get(i + 1)
                .map(PathBuf::from)
                .ok_or("--path needs a folder")
        })
        .transpose()?;
    let default = path.is_none();
    let desktop = path.or_else(|| fileops::desktop_dir(|key| std::env::var(key).ok()));
    let output_name = args
        .iter()
        .position(|arg| arg == "--output")
        .map(|i| {
            args.get(i + 1)
                .cloned()
                .ok_or("--output needs an output name")
        })
        .transpose()?;
    let Some(desktop) = desktop else {
        eprintln!("error: HOME is not set");
        return Ok(ExitCode::from(2));
    };
    let desktop = std::path::absolute(desktop)?;
    // Only the default folder is made; a missing --path folder stays a warning.
    if default && !desktop.exists() {
        match fs::create_dir_all(&desktop) {
            Ok(()) => println!("desktop created dir={}", desktop.display()),
            Err(e) => eprintln!("warning: desktop folder {}: {e}", desktop.display()),
        }
    }
    // Created first: it blocks the signals so that they arrive through the event loop.
    let signals = Signals::new(&[Signal::SIGINT, Signal::SIGTERM, Signal::SIGCHLD])?;

    let conn = Connection::connect_to_env()?;
    let (globals, event_queue) = registry_queue_init::<State>(&conn)?;
    let qh = event_queue.handle();

    let interfaces: Vec<String> = globals
        .contents()
        .clone_list()
        .into_iter()
        .map(|g| g.interface)
        .collect();
    let interfaces: Vec<&str> = interfaces.iter().map(String::as_str).collect();
    let caps = match Capabilities::from_globals(&interfaces) {
        Ok(caps) => caps,
        Err(missing) => {
            eprintln!("error: compositor lacks {}", missing.0);
            return Ok(ExitCode::from(2));
        }
    };
    let compositor = Compositor::detect(|key| std::env::var(key).ok());
    let _quirks = Quirks::for_compositor(compositor);
    let strategy = caps.background();
    let layer_shell = LayerShell::bind(&globals, &qh)?;
    // `on_demand` exists since version 4; on older versions it is a protocol error.
    let version = ProvidesBoundGlobal::<ZwlrLayerShellV1, 4>::bound_global(&layer_shell)?.version();
    let keyboard = version >= 4;

    println!("compositor={compositor}");
    for (name, value) in caps.fields() {
        println!("capability {name}={}", if value { "yes" } else { "no" });
    }
    println!("background={strategy:?}");
    println!("keyboard={}", if keyboard { "on_demand" } else { "none" });
    if !keyboard {
        eprintln!(
            "warning: zwlr_layer_shell_v1 version {version} lacks on_demand keyboard interactivity; the keyboard is off"
        );
    }
    if !caps.data_device {
        eprintln!("warning: compositor lacks wl_data_device_manager; drag and drop is off");
    }
    if !caps.xdg_shell {
        eprintln!("warning: compositor lacks xdg_wm_base; the context menu is off");
    }
    if strategy == BackgroundStrategy::FullShm {
        eprintln!(
            "warning: compositor lacks wp_viewporter; the background uses a full-size buffer"
        );
    }
    let entries = fileops::list(&desktop).unwrap_or_else(|e| {
        eprintln!("warning: desktop folder {}: {e}", desktop.display());
        Vec::new()
    });
    println!(
        "desktop dir={} entries={}",
        desktop.display(),
        entries.len()
    );
    let positions = fileops::state_home(|key| std::env::var(key).ok())
        .map(|dir| dir.join("dotdesktop/positions"));
    let saved = match &positions {
        Some(path) => {
            let saved = positions::load(path).unwrap_or_else(|e| {
                eprintln!("warning: positions {}: {e}", path.display());
                HashMap::new()
            });
            println!("positions path={} loaded={}", path.display(), saved.len());
            saved
        }
        None => {
            println!("positions none");
            HashMap::new()
        }
    };
    let watch = fileops::Watch::new(&desktop)
        .inspect(|_| println!("watch dir={}", desktop.display()))
        .map_err(|e| eprintln!("warning: watch {}: {e}", desktop.display()))
        .ok();
    let env = |key: &str| std::env::var(key).ok();
    let mime_db = fileops::MimeDb::load(&fileops::data_dirs(env));
    // shortcut: fixed Adwaita theme, read the user's icon theme setting when another theme is needed
    let theme = fileops::IconTheme::load("Adwaita", &fileops::icon_dirs(env));
    // The menu reads its colours at each open; the theme watch updates the highlight and the font.
    let colors = theme::load(env);
    let theme_watch = fileops::Watch::files(&theme::watch_dirs(env))
        .map_err(|e| eprintln!("warning: theme watch: {e}"))
        .ok();
    let font = label::find_font(colors.font_family.as_deref());
    match &font {
        Some(path) => println!("font path={}", path.display()),
        None => println!("font none"),
    }

    let compositor_state = CompositorState::bind(&globals, &qh)?;
    let shm = Shm::bind(&globals, &qh)?;
    let subcompositor =
        SubcompositorState::bind(compositor_state.wl_compositor().clone(), &globals, &qh)?;
    let file_buffer = solid_shm_buffer(&shm, icon::SIZE, icon::SIZE, 0xFF35_84E4, &qh)?;
    let folder_buffer = solid_shm_buffer(&shm, icon::SIZE, icon::SIZE, 0xFFE5_A50A, &qh)?;

    // Bound before the layer surface: every `new_output` then comes before its first configure.
    let output_state = OutputState::new(&globals, &qh);
    let layer = layer_surface(&layer_shell, &compositor_state, keyboard, None, &qh);
    let viewporter = match strategy {
        BackgroundStrategy::FullShm => None,
        _ => Some(globals.bind::<WpViewporter, _, _>(&qh, 1..=1, ())?),
    };
    let viewport = viewporter
        .as_ref()
        .map(|viewporter| viewporter.get_viewport(layer.wl_surface(), &qh, ()));
    // The scale needs the viewports; without one every buffer stays at scale 1.
    let fractional_manager = match (caps.fractional_scale, &viewporter) {
        (true, Some(_)) => {
            Some(globals.bind::<WpFractionalScaleManagerV1, _, _>(&qh, 1..=1, ())?)
        }
        _ => None,
    };
    let fractional = (fractional_manager.as_ref())
        .map(|manager| manager.get_fractional_scale(layer.wl_surface(), &qh, ()));
    let single_pixel = (strategy == BackgroundStrategy::SinglePixel)
        .then(|| globals.bind::<WpSinglePixelBufferManagerV1, _, _>(&qh, 1..=1, ()))
        .transpose()?;
    let buffer = match (&single_pixel, strategy) {
        (Some(manager), _) => Some(manager.create_u32_rgba_buffer(0, 0, 0, 0, &qh, ())),
        (None, BackgroundStrategy::FullShm) => None,
        (None, _) => Some(solid_shm_buffer(&shm, 1, 1, 0, &qh)?),
    };
    let highlight_buffer = highlight_buffer(
        single_pixel.as_ref(),
        strategy,
        &shm,
        colors.highlight(),
        &qh,
    )?;

    // First commit without a buffer asks for the first configure.
    layer.commit();

    let mut event_loop = EventLoop::<State>::try_new()?;
    let dnd = match caps.data_device {
        true => Some(dnd::Dnd::bind(&globals, &qh, event_loop.handle())?),
        false => None,
    };
    let xdg_shell = match caps.xdg_shell {
        true => Some(XdgShell::bind(&globals, &qh)?),
        false => None,
    };

    let mut state = State {
        registry_state: RegistryState::new(&globals),
        output_state,
        shm,
        layer_shell,
        keyboard,
        layer,
        viewport,
        buffer,
        compositor_state,
        viewporter,
        highlight_buffer,
        single_pixel,
        strategy,
        colors,
        subcompositor,
        file_buffer,
        folder_buffer,
        desktop,
        width: 0,
        height: 0,
        entries,
        positions,
        saved,
        dropped: HashMap::new(),
        hide_trash: args.iter().any(|arg| arg == "--hide-trash"),
        hide_my_computer: args.iter().any(|arg| arg == "--hide-my-computer"),
        trash: fileops::home_trash(env),
        trash_full: false,
        rasters: HashMap::new(),
        mime_db,
        theme,
        font,
        icons: Vec::new(),
        dnd,
        xdg_shell,
        menu: None,
        history: undo::History::default(),
        ctrl: false,
        shift: false,
        cursor: None,
        edit: None,
        children: Vec::new(),
        configured: false,
        lost: false,
        output_name,
        on_output: false,
        scale: 120,
        fractional_manager,
        fractional,
        probe,
        exit: false,
    };

    WaylandSource::new(conn.clone(), event_queue)
        .insert(event_loop.handle())
        .map_err(|e| e.error)?;
    event_loop
        .handle()
        .insert_source(signals, |event, _, state| match event.signal() {
            Signal::SIGCHLD => state.reap(),
            _ => state.exit = true,
        })
        .map_err(|e| e.error)?;
    if let Some(watch) = watch {
        let qh = qh.clone();
        // shortcut: one full list per wakeup, no debounce; coalesce bursts when large copies into the desktop folder show lag
        let source = Generic::new(watch, Interest::READ, Mode::Level);
        event_loop
            .handle()
            .insert_source(source, move |_, watch, state| {
                match watch.drain() {
                    Err(e) => {
                        eprintln!("warning: watch: {e}");
                        return Ok(PostAction::Remove);
                    }
                    Ok(0) => {}
                    Ok(_) => {
                        let entries = fileops::list(&state.desktop).unwrap_or_else(|e| {
                            eprintln!("warning: desktop folder {}: {e}", state.desktop.display());
                            Vec::new()
                        });
                        state.update(entries, &qh);
                    }
                }
                Ok(PostAction::Continue)
            })
            .map_err(|e| e.error)?;
    }
    if !state.hide_trash
        && let Some(dir) = &state.trash
    {
        match fileops::Watch::follow(&dir.join("files")) {
            Ok(watch) => {
                let source = Generic::new(watch, Interest::READ, Mode::Level);
                let handle = qh.clone();
                event_loop
                    .handle()
                    .insert_source(source, move |_, watch, state| {
                        match watch.drain() {
                            Ok(0) => (),
                            Ok(_) => state.refresh_trash(&handle),
                            Err(e) => {
                                eprintln!("warning: trash watch: {e}");
                                return Ok(PostAction::Remove);
                            }
                        }
                        Ok(PostAction::Continue)
                    })
                    .map_err(|e| e.error)?;
            }
            Err(e) => eprintln!("warning: trash watch: {e}"),
        }
        state.refresh_trash(&qh);
    }
    // shortcut: theme folders that are missing at start are not watched; restart after dotshell is installed
    if let Some(watch) = theme_watch {
        let qh = qh.clone();
        let source = Generic::new(watch, Interest::READ, Mode::Level);
        event_loop
            .handle()
            .insert_source(source, move |_, watch, state| match watch.drain() {
                Err(e) => {
                    eprintln!("warning: theme watch: {e}");
                    Ok(PostAction::Remove)
                }
                Ok(0) => Ok(PostAction::Continue),
                Ok(_) => {
                    state.theme_reload(&qh);
                    Ok(PostAction::Continue)
                }
            })
            .map_err(|e| e.error)?;
    }
    let result: Result<(), Box<dyn Error>> = loop {
        if state.exit {
            break conn.roundtrip().map(drop).map_err(Into::into);
        }
        if let Err(e) = event_loop.dispatch(None, &mut state) {
            break Err(e.into());
        }
        state.selection_cleared();
    };
    if let Err(e) = result {
        if let Some(e) = conn.protocol_error() {
            eprintln!("error: wayland protocol error: {e}");
            return Ok(ExitCode::FAILURE);
        }
        eprintln!("compositor connection lost: {e}");
    }
    Ok(ExitCode::SUCCESS)
}

/// A full-output layer surface on `output`, or on the compositor's choice of output with
/// `None`, not yet committed.
fn layer_surface(
    layer_shell: &LayerShell,
    compositor: &CompositorState,
    keyboard: bool,
    output: Option<&wl_output::WlOutput>,
    qh: &QueueHandle<State>,
) -> LayerSurface {
    let surface = compositor.create_surface(qh);
    let layer =
        layer_shell.create_layer_surface(qh, surface, Layer::Bottom, Some("dotdesktop"), output);
    layer.set_anchor(Anchor::all());
    layer.set_exclusive_zone(0);
    layer.set_keyboard_interactivity(match keyboard {
        true => KeyboardInteractivity::OnDemand,
        false => KeyboardInteractivity::None,
    });
    layer
}

/// The shared highlight buffer in premultiplied `color`: 1×1 (single-pixel or shm) for a
/// viewport, cell-size with `FullShm`.
fn highlight_buffer(
    single_pixel: Option<&WpSinglePixelBufferManagerV1>,
    strategy: BackgroundStrategy,
    shm: &Shm,
    color: u32,
    qh: &QueueHandle<State>,
) -> Result<WlBuffer, Box<dyn Error>> {
    if let Some(manager) = single_pixel {
        // Premultiplied 32-bit channels.
        let [a, r, g, b] = color.to_be_bytes().map(|c| u32::from(c) * 0x0101_0101);
        return Ok(manager.create_u32_rgba_buffer(r, g, b, a, qh, ()));
    }
    match strategy {
        BackgroundStrategy::FullShm => {
            solid_shm_buffer(shm, icon::CELL_W as u32, icon::CELL_H as u32, color, qh)
        }
        _ => solid_shm_buffer(shm, 1, 1, color, qh),
    }
}

/// An ARGB8888 buffer filled with one premultiplied colour; `0` is fully transparent.
fn solid_shm_buffer(
    shm: &Shm,
    width: u32,
    height: u32,
    argb: u32,
    qh: &QueueHandle<State>,
) -> Result<WlBuffer, Box<dyn Error>> {
    shm_buffer(
        shm,
        width,
        height,
        |bytes| {
            // New pool memory is already zero; writing zeros would only touch pages and grow RSS.
            if argb != 0 {
                for pixel in bytes.as_chunks_mut::<4>().0 {
                    *pixel = argb.to_le_bytes();
                }
            }
        },
        qh,
    )
}

/// An ARGB8888 buffer whose zeroed pixel bytes `fill` writes; the pool is unmapped after.
fn shm_buffer(
    shm: &Shm,
    width: u32,
    height: u32,
    fill: impl FnOnce(&mut [u8]),
    qh: &QueueHandle<State>,
) -> Result<WlBuffer, Box<dyn Error>> {
    let (w, h) = (width as i32, height as i32);
    let mut pool = RawPool::new((w * h * 4) as usize, shm)?;
    fill(&mut pool.mmap()[..]);
    Ok(pool.create_buffer(0, w, h, w * 4, wl_shm::Format::Argb8888, (), qh))
}

struct State {
    registry_state: RegistryState,
    output_state: OutputState,
    shm: Shm,
    layer_shell: LayerShell,
    /// `on_demand` keyboard interactivity of the layer surface.
    keyboard: bool,
    layer: LayerSurface,
    viewport: Option<WpViewport>,
    buffer: Option<WlBuffer>,
    compositor_state: CompositorState,
    /// `None` when the compositor lacks `wp_viewporter`.
    viewporter: Option<WpViewporter>,
    /// Shared by all selection highlights: 1×1 scaled by a viewport, or cell-size without one.
    highlight_buffer: WlBuffer,
    /// Makes the 1×1 buffers with `BackgroundStrategy::SinglePixel`.
    single_pixel: Option<WpSinglePixelBufferManagerV1>,
    strategy: BackgroundStrategy,
    /// The dotshell theme of the highlight and the font.
    colors: Theme,
    subcompositor: SubcompositorState,
    /// Placeholder rasters, one per kind, for entries without a theme icon.
    file_buffer: WlBuffer,
    folder_buffer: WlBuffer,
    desktop: PathBuf,
    /// Output width of the last configure.
    width: u32,
    /// Output height of the last configure: the grid height.
    height: u32,
    /// Desktop folder entries, turned into `icons` at the first configure.
    entries: Vec<fileops::Entry>,
    /// The positions file; `None` without `HOME` and `XDG_STATE_HOME`.
    positions: Option<PathBuf>,
    /// The cells in the positions file (or of the icons, after a failed write).
    saved: HashMap<String, positions::Cell>,
    /// The cells of dropped entries (`drop.rs`), taken by the next `sync`.
    dropped: HashMap<String, positions::Cell>,
    hide_trash: bool,
    hide_my_computer: bool,
    /// The home trash; `None` without `HOME` and `XDG_DATA_HOME`.
    trash: Option<PathBuf>,
    trash_full: bool,
    /// One icon lookup and one raster per MIME type, shared by its icons.
    /// shortcut: rasters stay cached after their last icon is removed; free them when many MIME types come and go
    rasters: HashMap<String, (Option<PathBuf>, Option<WlBuffer>)>,
    mime_db: fileops::MimeDb,
    theme: fileops::IconTheme,
    /// Label font file, read only while labels are drawn.
    font: Option<PathBuf>,
    icons: Vec<icon::DesktopIcon>,
    /// Drop target and drag source; `None` when the compositor lacks `wl_data_device_manager`.
    dnd: Option<dnd::Dnd>,
    /// `None` when the compositor lacks `xdg_wm_base`: no context menu.
    xdg_shell: Option<XdgShell>,
    /// The open context menu.
    menu: Option<menu::Menu>,
    /// Undo and redo steps of the desktop's own actions.
    history: undo::History,
    /// The Control modifier of the focused keyboard.
    ctrl: bool,
    /// The Shift modifier of the focused keyboard.
    shift: bool,
    /// The URI of the cursor icon: where arrow keys start.
    cursor: Option<String>,
    /// The open label edit (F2).
    edit: Option<rename::Edit>,
    /// Started apps until they exit; still-running apps are not killed at exit.
    children: Vec<Child>,
    configured: bool,
    /// The layer surface was closed; set until the first configure of a new one.
    lost: bool,
    /// The `--output` name: the output that the layer surface goes to when it exists.
    output_name: Option<String>,
    /// The layer surface was made on the `--output` output.
    on_output: bool,
    /// The output scale in 120ths (`wp_fractional_scale_v1`, or the integer
    /// `preferred_buffer_scale` without it); icon rasters and text are drawn at it. Stays 120
    /// without `wp_viewporter`.
    scale: u32,
    fractional_manager: Option<WpFractionalScaleManagerV1>,
    /// The preferred scale of the layer surface; `None` without the protocol or a viewporter.
    fractional: Option<WpFractionalScaleV1>,
    probe: bool,
    exit: bool,
}

impl State {
    /// Replaces the layer surface with a new one on `output`, or on the compositor's choice of
    /// output with `None`.
    fn new_layer(&mut self, output: Option<&wl_output::WlOutput>, qh: &QueueHandle<Self>) {
        if let Some(viewport) = self.viewport.take() {
            viewport.destroy();
        }
        // Dropping the old `LayerSurface` destroys its role object, then its `wl_surface`.
        self.layer = layer_surface(
            &self.layer_shell,
            &self.compositor_state,
            self.keyboard,
            output,
            qh,
        );
        self.on_output = output.is_some();
        self.viewport = (self.viewporter.as_ref())
            .map(|viewporter| viewporter.get_viewport(self.layer.wl_surface(), qh, ()));
        if let Some(old) = self.fractional.take() {
            old.destroy();
        }
        self.fractional = (self.fractional_manager.as_ref())
            .map(|manager| manager.get_fractional_scale(self.layer.wl_surface(), qh, ()));
        self.layer.commit();
        println!("layer new");
    }

    /// Everything on the layer surface goes, without a commit on it; the icons are made again at
    /// the first configure of a new surface.
    fn layer_teardown(&mut self) {
        self.menu_close("layer");
        let edit = self.edit.take();
        if let Some(edit) = &edit {
            println!("rename cancel uri={}", edit.uri);
        }
        self.pointer_reset();
        let icons = std::mem::take(&mut self.icons);
        // Before a configure `entries` is the list and there are no icons.
        if self.configured {
            self.entries = icons
                .iter()
                .filter_map(|icon| icon.entry.file().cloned())
                .collect();
        }
        for icon in icons {
            icon.destroy();
        }
        if let Some(edit) = edit {
            edit.destroy();
        }
    }

    /// A new list of the desktop folder; before the first configure it only replaces `entries`.
    fn update(&mut self, entries: Vec<fileops::Entry>, qh: &QueueHandle<Self>) {
        if !self.configured {
            self.entries = entries;
            return;
        }
        println!("watch entries={}", entries.len());
        self.sync(entries, qh);
        // Sync mode: new icons and removals apply with this commit.
        self.layer.commit();
    }

    fn refresh_trash(&mut self, qh: &QueueHandle<Self>) {
        let Some(dir) = &self.trash else { return };
        let full = match fileops::trash::has_items(dir) {
            Ok(full) => full,
            Err(e) => return eprintln!("warning: trash contents: {e}"),
        };
        if self.trash_full == full {
            return;
        }
        self.trash_full = full;
        let Some(index) = self
            .icons
            .iter()
            .position(|icon| icon.entry == icon::Item::Trash)
        else {
            return;
        };
        let (name, _, buffer) = self.icon_raster(&icon::Item::Trash, qh);
        println!("trash icon={name}");
        let icon = &mut self.icons[index];
        icon.buffer = buffer;
        icon.surface.attach(Some(&icon.buffer), 0, 0);
        icon.surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
        icon.surface.commit();
        self.layer.commit();
    }

    fn icon_raster(
        &mut self,
        entry: &icon::Item,
        qh: &QueueHandle<Self>,
    ) -> (&str, String, WlBuffer) {
        use icon::Item;
        let mime = match entry {
            Item::File(e) => self.mime_db.mime_type(&e.name, e.kind),
            Item::Computer => "computer",
            Item::Trash if self.trash_full => "user-trash-full",
            Item::Trash => "user-trash",
        };
        let folder = entry
            .file()
            .is_some_and(|e| e.kind == fileops::Kind::Folder);
        let (path, buffer) = self.rasters.entry(mime.to_string()).or_insert_with(|| {
            let px = label::scaled(icon::SIZE, self.scale);
            let names = if entry.file().is_some() {
                self.mime_db.icon_names(mime)
            } else {
                vec![mime.into()]
            };
            let path = self.theme.lookup(&names, px);
            let tint = folder.then(|| self.colors.folder_tint()).flatten();
            let buffer = path
                .as_deref()
                .and_then(|p| raster::load(p, px, tint))
                .or_else(|| raster::builtin(mime, px))
                .map(|pixels| {
                    let fill = |bytes: &mut [u8]| bytes.copy_from_slice(&pixels);
                    shm_buffer(&self.shm, px, px, fill, qh).expect("create icon wl_shm buffer")
                });
            (path, buffer)
        });
        let buffer = buffer.as_ref().unwrap_or(if folder {
            &self.folder_buffer
        } else {
            &self.file_buffer
        });
        let path = path
            .as_ref()
            .map_or("none".into(), |p| p.display().to_string());

        (mime, path, buffer.clone())
    }

    /// Makes `icons` match `entries`: icons of equal entries stay in their cells, others are
    /// removed or made in placed cells; then saves the cells when they changed.
    fn sync(&mut self, entries: Vec<fileops::Entry>, qh: &QueueHandle<Self>) {
        use icon::Item;
        let files = entries.len();
        let entries: Vec<_> = entries
            .into_iter()
            .map(Item::File)
            .chain((!self.hide_my_computer).then_some(Item::Computer))
            .chain((!self.hide_trash).then_some(Item::Trash))
            .collect();
        let wanted: HashSet<_> = entries.iter().collect();
        let mut kept = HashMap::new();
        for icon in std::mem::take(&mut self.icons) {
            if wanted.contains(&icon.entry) {
                kept.insert(icon.entry.clone(), icon);
            } else {
                println!("remove uri={}", icon.uri);
                let uri = icon.uri.clone();
                icon.destroy();
                // A later draw would attach to the destroyed label surface.
                if let Some(edit) = self.edit.take_if(|edit| edit.uri == uri) {
                    println!("rename cancel uri={uri}");
                    edit.destroy();
                }
            }
        }
        // Font bytes live only until the new labels are drawn.
        let font_data = match entries.len() > kept.len() {
            true => self.font.clone().and_then(|path| match fs::read(&path) {
                Ok(data) => Some((path, data)),
                Err(e) => {
                    eprintln!("warning: font {}: {e}", path.display());
                    None
                }
            }),
            false => None,
        };
        let font = font_data.as_ref().and_then(|(path, data)| {
            ab_glyph::FontRef::try_from_slice(data)
                .map_err(|e| eprintln!("warning: font {}: {e}", path.display()))
                .ok()
        });
        let grid = self.grid();
        let taken: HashSet<_> = kept.values().map(|icon| icon.cell).collect();
        let new: Vec<&str> = (entries.iter())
            .filter(|entry| !kept.contains_key(*entry))
            .map(Item::position_key)
            .collect();
        // `saved` stays the file content, so `save_positions` still writes the dropped cells.
        let mut wish = self.saved.clone();
        for item in &entries {
            if let Some(cell) = item.default_cell(grid) {
                wish.entry(item.position_key().to_owned()).or_insert(cell);
            }
        }
        wish.extend(std::mem::take(&mut self.dropped));
        let mut cells = positions::place(&new, &wish, &taken, grid.columns, grid.rows).into_iter();
        for entry in entries {
            if let Some(icon) = kept.remove(&entry) {
                self.icons.push(icon);
                continue;
            }
            let cell = cells.next().expect("one placed cell per new entry");
            let (x, y) = grid.position(cell);
            let (name, uri) = match &entry {
                Item::File(e) => (e.name.as_str(), fileops::file_uri(&e.path)),
                Item::Computer => ("My computer", "file:///".into()),
                Item::Trash => ("Trash", "trash:///".into()),
            };
            let (mime, path, buffer) = self.icon_raster(&entry, qh);
            let prefix = if entry.file().is_some() {
                ""
            } else {
                "system "
            };
            println!(
                "{prefix}icon x={x} y={y} size={} mime={mime} icon={path} uri={uri}",
                icon::SIZE
            );
            let label = font.as_ref().map(|font| {
                let label = label::render(font, name, self.scale);
                let (lx, ly) = (x + icon::LABEL_OFFSET.0, y + icon::LABEL_OFFSET.1);
                println!(
                    "{prefix}label x={lx} y={ly} w={} h={} lines={} elided={} name={}",
                    label::WIDTH,
                    label.height,
                    label.lines,
                    if label.elided { "yes" } else { "no" },
                    name
                );
                let fill = |bytes: &mut [u8]| bytes.copy_from_slice(&label.pixels);
                let buffer = shm_buffer(&self.shm, label.width, label.buffer_height, fill, qh)
                    .expect("create label wl_shm buffer");
                (buffer, label.height)
            });
            self.icons.push(icon::DesktopIcon::new(
                &self.subcompositor,
                self.viewporter.as_ref(),
                self.layer.wl_surface(),
                entry,
                cell,
                grid,
                &buffer,
                label,
                uri,
                qh,
            ));
        }
        let made = self
            .rasters
            .iter()
            .filter(|(mime, (_, b))| mime.contains('/') && b.is_some())
            .count();
        let labels = self
            .icons
            .iter()
            .filter(|icon| icon.entry.file().is_some() && icon.label.is_some())
            .count();
        println!("icons={files} rasters={made} labels={labels}");
        self.save_positions();
    }

    /// A new output scale: the icon rasters and labels are drawn again at it. The icons are made
    /// again in their cells, as after an output loss; the selection ends.
    fn set_scale(&mut self, scale: u32, qh: &QueueHandle<Self>) {
        if scale == self.scale || scale == 0 {
            return;
        }
        self.scale = scale;
        println!(
            "scale {scale}/120 icon_px={} label_px={}",
            label::scaled(icon::SIZE, scale),
            label::scaled(label::WIDTH, scale)
        );
        if !self.configured {
            // No icons yet; the first configure draws at the new scale.
            self.free_rasters();
            return;
        }
        self.layer_teardown();
        self.free_rasters();
        let entries = std::mem::take(&mut self.entries);
        self.sync(entries, qh);
        self.layer.commit();
    }

    /// Reads the dotshell theme again: a new highlight colour goes on all highlights, a new font
    /// family or folder colour draws the icons again (as a scale change does).
    fn theme_reload(&mut self, qh: &QueueHandle<Self>) {
        let colors = theme::load(|key| std::env::var(key).ok());
        if colors == self.colors {
            return;
        }
        println!("theme reload");
        if colors.highlight() != self.colors.highlight() {
            let buffer = highlight_buffer(
                self.single_pixel.as_ref(),
                self.strategy,
                &self.shm,
                colors.highlight(),
                qh,
            );
            match buffer {
                Ok(buffer) => {
                    for icon in &self.icons {
                        icon.set_highlight_buffer(&buffer);
                    }
                    self.band_show(&buffer);
                    self.layer.commit();
                    std::mem::replace(&mut self.highlight_buffer, buffer).destroy();
                }
                Err(e) => eprintln!("warning: theme highlight: {e}"),
            }
        }
        let font_changed = colors.font_family != self.colors.font_family;
        let tint_changed = colors.folder_tint() != self.colors.folder_tint();
        self.colors = colors;
        if font_changed {
            self.font = label::find_font(self.colors.font_family.as_deref());
            match &self.font {
                Some(path) => println!("font path={}", path.display()),
                None => println!("font none"),
            }
        }
        if (font_changed || tint_changed) && self.configured {
            self.layer_teardown();
            if tint_changed {
                self.free_rasters();
            }
            let entries = std::mem::take(&mut self.entries);
            self.sync(entries, qh);
            self.layer.commit();
        }
    }

    fn free_rasters(&mut self) {
        for (_, buffer) in std::mem::take(&mut self.rasters).into_values() {
            if let Some(buffer) = buffer {
                buffer.destroy();
            }
        }
    }

    /// The icon grid of the last configure's size.
    fn grid(&self) -> icon::Grid {
        icon::Grid::new(self.width, self.height)
    }

    /// Moves the icons outside the grid to the first free cells and the others to their cells'
    /// new positions (the column gaps follow the width), then saves the cells.
    fn relayout(&mut self) {
        let grid = self.grid();
        let mut taken = HashSet::new();
        let mut outside = Vec::new();
        for icon in &mut self.icons {
            let cell = icon
                .entry
                .default_cell(grid)
                .filter(|_| !self.saved.contains_key(icon.entry.position_key()))
                .unwrap_or(icon.cell);
            if grid.contains(cell) && taken.insert(cell) {
                icon.move_to(cell, grid);
            } else {
                outside.push(icon);
            }
        }
        let names: Vec<_> = outside
            .iter()
            .map(|icon| icon.entry.position_key())
            .collect();
        let cells = positions::place(&names, &HashMap::new(), &taken, grid.columns, grid.rows);
        for (icon, cell) in outside.into_iter().zip(cells) {
            icon.move_to(cell, grid);
            let (x, y) = icon.position;
            println!("move uri={} x={x} y={y}", icon.uri);
        }
        self.save_positions();
    }

    /// Saves the cells of all icons when they differ from `saved`; never with `--probe`. An
    /// empty icon list (a failed list or a missing folder) keeps the file.
    fn save_positions(&mut self) {
        let grid = self.grid();
        let mut cells = HashMap::new();
        // Keep hidden shortcuts and positions from a missing or empty desktop folder.
        let empty = !self.icons.iter().any(|icon| icon.entry.file().is_some());
        for (key, &cell) in &self.saved {
            if empty || key.starts_with('/') {
                cells.insert(key.clone(), cell);
            }
        }
        for icon in &self.icons {
            if icon.entry.default_cell(grid) != Some(icon.cell)
                || self.saved.contains_key(icon.entry.position_key())
            {
                cells.insert(icon.entry.position_key().to_owned(), icon.cell);
            }
        }
        if cells == self.saved {
            return;
        }
        self.saved = cells;
        let Some(path) = self.positions.as_ref().filter(|_| !self.probe) else {
            return;
        };
        match positions::save(path, &self.saved) {
            Ok(()) => println!("positions saved={}", self.saved.len()),
            Err(e) => eprintln!("warning: positions {}: {e}", path.display()),
        }
    }
}

impl LayerShellHandler for State {
    /// The output is gone: the surface is torn down and made again on the compositor's choice.
    fn closed(&mut self, _: &Connection, qh: &QueueHandle<Self>, _: &LayerSurface) {
        println!("layer closed");
        self.layer_teardown();
        match self.configured {
            true => self.new_layer(None, qh),
            // Closed before its first configure: no output is left, so wait for `new_output`.
            false => println!("layer wait"),
        }
        self.configured = false;
        self.lost = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        _: &LayerSurface,
        configure: LayerSurfaceConfigure,
        _: u32,
    ) {
        let (w, h) = configure.new_size;
        match &self.viewport {
            Some(viewport) => viewport.set_destination(w as i32, h as i32),
            None => {
                let buffer = solid_shm_buffer(&self.shm, w, h, 0, qh)
                    .expect("create full-size wl_shm buffer");
                if let Some(old) = self.buffer.replace(buffer) {
                    old.destroy();
                }
            }
        }
        let surface = self.layer.wl_surface();
        surface.attach(self.buffer.as_ref(), 0, 0);
        surface.damage_buffer(0, 0, i32::MAX, i32::MAX);
        if !self.configured {
            if let Some(name) = self.output_name.as_ref().filter(|_| !self.on_output) {
                eprintln!("warning: output {name} not found; on the compositor's choice of output");
            }
            self.lost = false;
            (self.width, self.height) = (w, h);
            let entries = std::mem::take(&mut self.entries);
            self.sync(entries, qh);
        } else if (w, h) != (self.width, self.height) {
            (self.width, self.height) = (w, h);
            println!("resize {w}x{h} rows={}", icon::grid_rows(h));
            self.relayout();
        }
        self.layer.commit();

        if !self.configured {
            self.configured = true;
            println!("configured {w}x{h}");
            self.exit |= self.probe;
        }
    }
}

impl CompositorHandler for State {
    /// The integer scale; used only without `wp_fractional_scale_v1`.
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        surface: &wl_surface::WlSurface,
        factor: i32,
    ) {
        let integer = self.fractional_manager.is_none() && self.viewporter.is_some();
        if integer && surface == self.layer.wl_surface() {
            self.set_scale(factor.max(1) as u32 * 120, qh);
        }
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for State {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }

    /// The `--output` output (at start or back after a loss) gets the desktop; after a loss with
    /// no output left, any new output does.
    fn new_output(&mut self, _: &Connection, qh: &QueueHandle<Self>, output: wl_output::WlOutput) {
        let name = self.output_state.info(&output).and_then(|info| info.name);
        // A new global is never the output of the current surface, so a name match is a move.
        if let Some(name) = name.filter(|name| self.output_name.as_ref() == Some(name)) {
            println!("layer move output={name}");
            self.layer_teardown();
            self.new_layer(Some(&output), qh);
            self.configured = false;
        } else if self.lost && !self.configured {
            self.new_layer(None, qh);
        }
    }

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ShmHandler for State {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for State {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }

    // Seats are bound only with the data device, so late seats go to `SeatState` only then.
    fn runtime_add_global(
        &mut self,
        conn: &Connection,
        qh: &QueueHandle<Self>,
        name: u32,
        interface: &str,
        version: u32,
    ) {
        OutputState::new_global(self, conn, qh, name, interface, version);
        if self.dnd.is_some() {
            SeatState::new_global(self, conn, qh, name, interface, version);
        }
    }

    fn runtime_remove_global(
        &mut self,
        conn: &Connection,
        qh: &QueueHandle<Self>,
        name: u32,
        interface: &str,
    ) {
        OutputState::remove_global(self, conn, qh, name, interface);
        if self.dnd.is_some() {
            SeatState::remove_global(self, conn, qh, name, interface);
        }
    }
}

delegate_noop!(State: WpViewporter);
delegate_noop!(State: WpViewport);
delegate_noop!(State: WpFractionalScaleManagerV1);

impl Dispatch<WpFractionalScaleV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &WpFractionalScaleV1,
        event: wp_fractional_scale_v1::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wp_fractional_scale_v1::Event::PreferredScale { scale } = event {
            state.set_scale(scale, qh);
        }
    }
}
delegate_noop!(State: WpSinglePixelBufferManagerV1);
// Background, icon, highlight, label, edit and menu buffers are never written after creation, so `release` needs no action.
delegate_noop!(State: ignore WlBuffer);
delegate_registry!(State);
smithay_client_toolkit::delegate_dispatch2!(State);
