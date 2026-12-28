//! Compositor detection: capabilities from `wl_registry`, identity from the environment.

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compositor {
    Sway,
    Hyprland,
    Niri,
    Kwin,
    Cosmic,
    Labwc,
    River,
    Wayfire,
    Unknown,
}

impl Compositor {
    /// First match of the RUST.md "Compositor identity" table.
    pub fn detect(env: impl Fn(&str) -> Option<String>) -> Compositor {
        // niri names its socket `niri.<display>.<pid>.sock`, so only a `NIRI_SOCKET` of the
        // current display wins over an inherited `SWAYSOCK` (niri nested in Sway).
        if let (Some(socket), Some(display)) = (env("NIRI_SOCKET"), env("WAYLAND_DISPLAY")) {
            let name = |p: &str| p.rsplit('/').next().unwrap_or_default().to_string();
            if name(&socket).contains(&format!(".{}.", name(&display))) {
                return Compositor::Niri;
            }
        }
        for (var, compositor) in [
            ("SWAYSOCK", Compositor::Sway),
            ("HYPRLAND_INSTANCE_SIGNATURE", Compositor::Hyprland),
            ("NIRI_SOCKET", Compositor::Niri),
        ] {
            if env(var).is_some() {
                return compositor;
            }
        }
        let desktops = env("XDG_CURRENT_DESKTOP").unwrap_or_default();
        for name in desktops.split(':') {
            let compositor = match name.to_ascii_lowercase().as_str() {
                "sway" => Compositor::Sway,
                "hyprland" => Compositor::Hyprland,
                "niri" => Compositor::Niri,
                "kde" => Compositor::Kwin,
                "cosmic" => Compositor::Cosmic,
                "labwc" => Compositor::Labwc,
                "river" => Compositor::River,
                "wayfire" => Compositor::Wayfire,
                _ => continue,
            };
            return compositor;
        }
        Compositor::Unknown
    }
}

impl fmt::Display for Compositor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Compositor::Sway => "sway",
            Compositor::Hyprland => "hyprland",
            Compositor::Niri => "niri",
            Compositor::Kwin => "kwin",
            Compositor::Cosmic => "cosmic",
            Compositor::Labwc => "labwc",
            Compositor::River => "river",
            Compositor::Wayfire => "wayfire",
            Compositor::Unknown => "unknown",
        })
    }
}

const REQUIRED: [&str; 5] = [
    "zwlr_layer_shell_v1",
    "wl_compositor",
    "wl_subcompositor",
    "wl_shm",
    "wl_seat",
];

#[derive(Debug, PartialEq, Eq)]
pub struct MissingGlobal(pub &'static str);

/// One field per optional global.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Capabilities {
    pub single_pixel_buffer: bool,
    pub viewporter: bool,
    pub fractional_scale: bool,
    pub cursor_shape: bool,
    pub text_input_v3: bool,
    pub data_device: bool,
    pub xdg_shell: bool,
}

impl Capabilities {
    pub fn from_globals(interfaces: &[&str]) -> Result<Capabilities, MissingGlobal> {
        if let Some(missing) = REQUIRED.iter().find(|g| !interfaces.contains(g)) {
            return Err(MissingGlobal(missing));
        }
        let has = |name| interfaces.contains(&name);
        Ok(Capabilities {
            single_pixel_buffer: has("wp_single_pixel_buffer_manager_v1"),
            viewporter: has("wp_viewporter"),
            fractional_scale: has("wp_fractional_scale_manager_v1"),
            cursor_shape: has("wp_cursor_shape_manager_v1"),
            text_input_v3: has("zwp_text_input_manager_v3"),
            data_device: has("wl_data_device_manager"),
            xdg_shell: has("xdg_wm_base"),
        })
    }

    /// `(name, value)` per field, in declaration order.
    pub fn fields(&self) -> [(&'static str, bool); 7] {
        [
            ("single_pixel_buffer", self.single_pixel_buffer),
            ("viewporter", self.viewporter),
            ("fractional_scale", self.fractional_scale),
            ("cursor_shape", self.cursor_shape),
            ("text_input_v3", self.text_input_v3),
            ("data_device", self.data_device),
            ("xdg_shell", self.xdg_shell),
        ]
    }

    pub fn background(&self) -> BackgroundStrategy {
        match (self.single_pixel_buffer, self.viewporter) {
            (true, true) => BackgroundStrategy::SinglePixel,
            (false, true) => BackgroundStrategy::TinyShm,
            (_, false) => BackgroundStrategy::FullShm,
        }
    }
}

/// How the transparent full-screen background buffer is made (RUST.md "Memory design").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackgroundStrategy {
    /// 1×1 `wp_single_pixel_buffer_v1` buffer, scaled by `wp_viewporter`.
    SinglePixel,
    /// 1×1 `wl_shm` buffer, scaled by `wp_viewporter`.
    TinyShm,
    /// Full-size transparent `wl_shm` buffer. Memory grows with the screen size.
    FullShm,
}

/// Per-compositor workarounds. Each field names the compositor and version in a comment.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Quirks {}

impl Quirks {
    pub fn for_compositor(_compositor: Compositor) -> Quirks {
        Quirks::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn detect(vars: &[(&str, &str)]) -> Compositor {
        Compositor::detect(|key| {
            vars.iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.to_string())
        })
    }

    #[test]
    fn swaysock_is_sway() {
        assert_eq!(detect(&[("SWAYSOCK", "/run/sway.sock")]), Compositor::Sway);
    }

    #[test]
    fn hyprland_signature_is_hyprland() {
        assert_eq!(
            detect(&[("HYPRLAND_INSTANCE_SIGNATURE", "abc")]),
            Compositor::Hyprland
        );
    }

    #[test]
    fn niri_socket_is_niri() {
        assert_eq!(
            detect(&[("NIRI_SOCKET", "/run/niri.sock")]),
            Compositor::Niri
        );
    }

    #[test]
    fn nested_niri_under_sway_is_niri() {
        assert_eq!(
            detect(&[
                ("SWAYSOCK", "/run/user/1000/sway-ipc.1000.1.sock"),
                ("NIRI_SOCKET", "/run/user/1000/niri.wayland-3.2.sock"),
                ("WAYLAND_DISPLAY", "wayland-3"),
            ]),
            Compositor::Niri
        );
    }

    #[test]
    fn niri_socket_of_another_display_is_not_first() {
        assert_eq!(
            detect(&[
                ("SWAYSOCK", "/run/user/1000/sway-ipc.1000.1.sock"),
                ("NIRI_SOCKET", "/run/user/1000/niri.wayland-1.2.sock"),
                ("WAYLAND_DISPLAY", "wayland-3"),
            ]),
            Compositor::Sway
        );
        assert_eq!(
            detect(&[
                ("SWAYSOCK", "/run/user/1000/sway-ipc.1000.1.sock"),
                ("NIRI_SOCKET", "/run/user/1000/niri.wayland-10.2.sock"),
                ("WAYLAND_DISPLAY", "wayland-1"),
            ]),
            Compositor::Sway
        );
    }

    #[test]
    fn xdg_current_desktop_names_case_insensitive() {
        for (name, expected) in [
            ("sway", Compositor::Sway),
            ("Hyprland", Compositor::Hyprland),
            ("niri", Compositor::Niri),
            ("KDE", Compositor::Kwin),
            ("COSMIC", Compositor::Cosmic),
            ("labwc", Compositor::Labwc),
            ("river", Compositor::River),
            ("Wayfire", Compositor::Wayfire),
        ] {
            assert_eq!(detect(&[("XDG_CURRENT_DESKTOP", name)]), expected, "{name}");
            let upper = name.to_ascii_uppercase();
            assert_eq!(
                detect(&[("XDG_CURRENT_DESKTOP", &upper)]),
                expected,
                "{upper}"
            );
        }
    }

    #[test]
    fn nothing_set_is_unknown() {
        assert_eq!(detect(&[]), Compositor::Unknown);
    }

    #[test]
    fn first_match_wins() {
        assert_eq!(
            detect(&[
                ("XDG_CURRENT_DESKTOP", "KDE"),
                ("SWAYSOCK", "/run/sway.sock")
            ]),
            Compositor::Sway
        );
    }

    #[test]
    fn xdg_current_desktop_is_split_on_colon() {
        assert_eq!(
            detect(&[("XDG_CURRENT_DESKTOP", "sway:wlroots")]),
            Compositor::Sway
        );
    }

    #[test]
    fn gnome_is_unknown() {
        assert_eq!(
            detect(&[("XDG_CURRENT_DESKTOP", "GNOME")]),
            Compositor::Unknown
        );
    }

    const OPTIONAL: [&str; 7] = [
        "wp_single_pixel_buffer_manager_v1",
        "wp_viewporter",
        "wp_fractional_scale_manager_v1",
        "wp_cursor_shape_manager_v1",
        "zwp_text_input_manager_v3",
        "wl_data_device_manager",
        "xdg_wm_base",
    ];

    fn caps(drop: &[&str]) -> Result<Capabilities, MissingGlobal> {
        let globals: Vec<&str> = REQUIRED
            .iter()
            .chain(OPTIONAL.iter())
            .copied()
            .filter(|g| !drop.contains(g))
            .collect();
        Capabilities::from_globals(&globals)
    }

    #[test]
    fn all_globals_give_all_capabilities() {
        let all = caps(&[]).unwrap();
        assert!(all.fields().iter().all(|(_, v)| *v));
    }

    #[test]
    fn each_required_global_missing_is_named() {
        for global in REQUIRED {
            assert_eq!(caps(&[global]), Err(MissingGlobal(global)));
        }
    }

    #[test]
    fn no_data_device_is_not_an_error() {
        assert!(!caps(&["wl_data_device_manager"]).unwrap().data_device);
    }

    #[test]
    fn no_xdg_shell_is_not_an_error() {
        assert!(!caps(&["xdg_wm_base"]).unwrap().xdg_shell);
    }

    #[test]
    fn single_pixel_and_viewporter_select_single_pixel() {
        assert_eq!(
            caps(&[]).unwrap().background(),
            BackgroundStrategy::SinglePixel
        );
    }

    #[test]
    fn viewporter_only_selects_tiny_shm() {
        assert_eq!(
            caps(&["wp_single_pixel_buffer_manager_v1"])
                .unwrap()
                .background(),
            BackgroundStrategy::TinyShm
        );
    }

    #[test]
    fn no_viewporter_selects_full_shm() {
        assert_eq!(
            caps(&["wp_viewporter"]).unwrap().background(),
            BackgroundStrategy::FullShm
        );
    }
}
