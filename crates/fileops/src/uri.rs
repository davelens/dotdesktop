//! `file://` URIs (RFC 8089), percent-encoded per RFC 3986.

use std::{os::unix::ffi::OsStrExt, path::Path};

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

#[cfg(test)]
mod tests {
    use std::{ffi::OsStr, os::unix::ffi::OsStrExt, path::Path};

    use super::file_uri;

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
