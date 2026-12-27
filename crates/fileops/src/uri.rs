//! `file://` URIs (RFC 8089), both directions, percent-encoded per RFC 3986.

use std::{
    ffi::OsStr,
    os::unix::ffi::OsStrExt,
    path::{Path, PathBuf},
};

/// `file://` plus the path bytes; bytes outside the unreserved set and `/` become `%XX`.
pub fn file_uri(path: &Path) -> String {
    debug_assert!(
        path.is_absolute(),
        "file_uri needs an absolute path: {path:?}"
    );
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            uri.push(byte as char);
        } else {
            uri.push_str(&format!("%{byte:02X}"));
        }
    }
    uri
}

/// The local path of a `file:` URI, with the rules of GLib `g_filename_from_uri`: host empty or
/// `localhost`, no fragment, `%XX` decoded (not to `\0` or `/`). `None` for anything else.
pub fn file_path(uri: &str) -> Option<PathBuf> {
    let scheme = uri.get(..5)?;
    if !scheme.eq_ignore_ascii_case("file:") || uri.contains('#') {
        return None;
    }
    let mut rest = &uri[5..];
    if let Some(after) = rest.strip_prefix("//") {
        let end = after.find('/')?;
        let host = &after[..end];
        if !(host.is_empty() || host.eq_ignore_ascii_case("localhost")) {
            return None;
        }
        rest = &after[end..];
    }
    if !rest.starts_with('/') {
        return None;
    }
    let mut bytes = Vec::with_capacity(rest.len());
    let mut iter = rest.bytes();
    while let Some(byte) = iter.next() {
        if byte != b'%' {
            bytes.push(byte);
            continue;
        }
        let hex = [iter.next()?, iter.next()?];
        let decoded = u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?;
        if !hex.iter().all(u8::is_ascii_hexdigit) || matches!(decoded, b'\0' | b'/') {
            return None;
        }
        bytes.push(decoded);
    }
    Some(PathBuf::from(OsStr::from_bytes(&bytes)))
}

#[cfg(test)]
mod tests {
    use std::{
        ffi::OsStr,
        os::unix::ffi::OsStrExt,
        path::{Path, PathBuf},
    };

    use super::{file_path, file_uri};

    #[test]
    fn file_path_decodes() {
        assert_eq!(
            file_path("file:///tmp/a%20b%23%3F%25%C3%A9"),
            Some(PathBuf::from("/tmp/a b#?%é"))
        );
        assert_eq!(
            file_path("file:///tmp/x%FF"),
            Some(PathBuf::from(OsStr::from_bytes(b"/tmp/x\xFF")))
        );
        assert_eq!(
            file_path("file:///tmp/a?b"),
            Some(PathBuf::from("/tmp/a?b"))
        );
    }

    #[test]
    fn file_path_hosts_and_case() {
        for uri in [
            "file://localhost/tmp/a",
            "FILE://LOCALHOST/tmp/a",
            "file:/tmp/a",
        ] {
            assert_eq!(file_path(uri), Some(PathBuf::from("/tmp/a")), "{uri}");
        }
    }

    #[test]
    fn file_path_round_trip() {
        for path in [
            Path::new("/tmp/a b#?%é"),
            Path::new("/a-._~b"),
            Path::new(OsStr::from_bytes(b"/tmp/x\xFF")),
        ] {
            assert_eq!(file_path(&file_uri(path)).as_deref(), Some(path));
        }
    }

    #[test]
    fn file_path_rejects() {
        for uri in [
            "",
            "http://localhost/a",
            "file://host/a",
            "file://localhost",
            "file:a",
            "file:///a%2Fb",
            "file:///a%00",
            "file:///a%zz",
            "file:///a%2",
            "file:///a#b",
        ] {
            assert_eq!(file_path(uri), None, "{uri}");
        }
    }

    #[test]
    fn reserved_and_non_ascii_bytes_are_encoded() {
        assert_eq!(
            file_uri(Path::new("/tmp/a b#?%é")),
            "file:///tmp/a%20b%23%3F%25%C3%A9"
        );
    }

    #[test]
    fn non_utf8_byte_is_encoded() {
        let path = Path::new(OsStr::from_bytes(b"/tmp/x\xFF"));
        assert_eq!(file_uri(path), "file:///tmp/x%FF");
    }

    #[test]
    fn unreserved_marks_stay() {
        assert_eq!(file_uri(Path::new("/a-._~b")), "file:///a-._~b");
    }
}
