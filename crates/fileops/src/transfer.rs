//! Transfer formats (RUST.md "Adapters: transfer formats"): one MIME type each, decode and
//! encode. The same formats serve drag and drop (`Registry::default`) and the clipboard
//! (`Registry::clipboard`).

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Intent {
    Copy,
    Cut,
}

/// The data of a transfer: raw URIs, no percent-decoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transfer {
    pub uris: Vec<String>,
    /// `None` when the format carries no intent.
    pub intent: Option<Intent>,
}

pub trait TransferFormat {
    fn mime(&self) -> &'static str;
    fn decode(&self, bytes: &[u8]) -> Option<Transfer>;
    fn encode(&self, transfer: &Transfer) -> Vec<u8>;
}

/// `text/uri-list` (RFC 2483): CRLF line ends, `#` comment lines.
pub struct UriList;

impl TransferFormat for UriList {
    fn mime(&self) -> &'static str {
        "text/uri-list"
    }

    fn decode(&self, bytes: &[u8]) -> Option<Transfer> {
        let uris: Vec<String> = std::str::from_utf8(bytes)
            .ok()?
            .split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(String::from)
            .collect();
        (!uris.is_empty()).then_some(Transfer { uris, intent: None })
    }

    fn encode(&self, transfer: &Transfer) -> Vec<u8> {
        transfer
            .uris
            .iter()
            .flat_map(|uri| [uri.as_bytes(), b"\r\n"])
            .flatten()
            .copied()
            .collect()
    }
}

/// `x-special/gnome-copied-files`, as Nautilus 51.2 writes and reads it
/// (`nautilus_clipboard_to_string`, `nautilus_clipboard_from_string`): `copy` or `cut`, then one
/// URI per line, `\n` line ends.
pub struct GnomeCopiedFiles;

impl TransferFormat for GnomeCopiedFiles {
    fn mime(&self) -> &'static str {
        "x-special/gnome-copied-files"
    }

    fn decode(&self, bytes: &[u8]) -> Option<Transfer> {
        let mut lines = std::str::from_utf8(bytes)
            .ok()?
            .split('\n')
            .map(|line| line.strip_suffix('\r').unwrap_or(line))
            .filter(|line| !line.is_empty());
        let intent = match lines.next()? {
            "copy" => Intent::Copy,
            "cut" => Intent::Cut,
            _ => return None,
        };
        let uris: Vec<String> = lines.map(String::from).collect();
        (!uris.is_empty()).then_some(Transfer {
            uris,
            intent: Some(intent),
        })
    }

    /// No line end after the last URI: Nautilus' parser rejects empty lines.
    fn encode(&self, transfer: &Transfer) -> Vec<u8> {
        let mut out = match transfer.intent {
            Some(Intent::Cut) => b"cut".to_vec(),
            Some(Intent::Copy) | None => b"copy".to_vec(),
        };
        for uri in &transfer.uris {
            out.push(b'\n');
            out.extend_from_slice(uri.as_bytes());
        }
        out
    }
}

/// The known formats in priority order.
pub struct Registry(Vec<Box<dyn TransferFormat>>);

/// Drag and drop: `text/uri-list` only.
impl Default for Registry {
    fn default() -> Registry {
        Registry(vec![Box::new(UriList)])
    }
}

impl Registry {
    /// The clipboard: the GNOME format first, as Nautilus offers it.
    pub fn clipboard() -> Registry {
        Registry(vec![Box::new(GnomeCopiedFiles), Box::new(UriList)])
    }

    /// The MIME types of the known formats in `offered`, in registry order: the first is the one
    /// to accept.
    pub fn known(&self, offered: &[String]) -> Vec<&'static str> {
        self.mimes()
            .into_iter()
            .filter(|mime| offered.iter().any(|o| o == mime))
            .collect()
    }

    pub fn get(&self, mime: &str) -> Option<&dyn TransferFormat> {
        self.0.iter().find(|f| f.mime() == mime).map(|f| &**f)
    }

    /// All MIME types in registry order.
    pub fn mimes(&self) -> Vec<&'static str> {
        self.0.iter().map(|f| f.mime()).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn uris(bytes: &[u8]) -> Option<Vec<String>> {
        UriList.decode(bytes).map(|t| t.uris)
    }

    #[test]
    fn uri_list_crlf_lines() {
        assert_eq!(
            uris(b"file:///a\r\nfile:///b%20c\r\n").unwrap(),
            ["file:///a", "file:///b%20c"]
        );
    }

    #[test]
    fn uri_list_lf_lines() {
        assert_eq!(
            uris(b"file:///a\nfile:///b\n").unwrap(),
            ["file:///a", "file:///b"]
        );
    }

    #[test]
    fn uri_list_skips_comment_lines() {
        assert_eq!(uris(b"# comment\r\nfile:///a\r\n").unwrap(), ["file:///a"]);
    }

    #[test]
    fn uri_list_without_final_line_end() {
        assert_eq!(
            uris(b"file:///a\r\nfile:///b").unwrap(),
            ["file:///a", "file:///b"]
        );
    }

    #[test]
    fn uri_list_empty_input() {
        assert_eq!(uris(b""), None);
        assert_eq!(uris(b"# only\r\n"), None);
    }

    #[test]
    fn uri_list_rejects_non_utf8() {
        assert_eq!(uris(b"file:///a\xff\r\n"), None);
    }

    #[test]
    fn uri_list_encode_crlf() {
        let t = Transfer {
            uris: vec!["file:///a".into(), "file:///b%20c".into()],
            intent: None,
        };
        assert_eq!(UriList.encode(&t), b"file:///a\r\nfile:///b%20c\r\n");
        assert_eq!(UriList.decode(&UriList.encode(&t)), Some(t));
    }

    #[test]
    fn registry_known_formats() {
        let registry = Registry::default();
        let offered = |m: &[&str]| m.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            registry.known(&offered(&[
                "application/x-gtk-local-dnd",
                "text/plain;charset=utf-8",
                "text/uri-list"
            ])),
            ["text/uri-list"]
        );
        assert!(registry.known(&offered(&["text/plain"])).is_empty());
        assert_eq!(
            registry.get("text/uri-list").map(|f| f.mime()),
            Some("text/uri-list")
        );
        assert!(registry.get("text/plain").is_none());
        assert_eq!(registry.mimes(), ["text/uri-list"]);
    }

    fn gnome(intent: Option<Intent>) -> Transfer {
        Transfer {
            uris: vec!["file:///a".into(), "file:///b%20c".into()],
            intent,
        }
    }

    #[test]
    fn gnome_encode() {
        let copy = gnome(Some(Intent::Copy));
        let cut = gnome(Some(Intent::Cut));
        assert_eq!(
            GnomeCopiedFiles.encode(&copy),
            b"copy\nfile:///a\nfile:///b%20c"
        );
        assert_eq!(
            GnomeCopiedFiles.encode(&cut),
            b"cut\nfile:///a\nfile:///b%20c"
        );
        assert_eq!(
            GnomeCopiedFiles.encode(&gnome(None)),
            b"copy\nfile:///a\nfile:///b%20c"
        );
        assert_eq!(
            GnomeCopiedFiles.decode(&GnomeCopiedFiles.encode(&copy)),
            Some(copy)
        );
        assert_eq!(
            GnomeCopiedFiles.decode(&GnomeCopiedFiles.encode(&cut)),
            Some(cut)
        );
    }

    #[test]
    fn gnome_decode() {
        assert_eq!(
            GnomeCopiedFiles.decode(b"cut\nfile:///a\nfile:///b%20c\n"),
            Some(gnome(Some(Intent::Cut)))
        );
        assert_eq!(
            GnomeCopiedFiles.decode(b"copy\r\nfile:///a\r\n\r\nfile:///b\r\n"),
            Some(Transfer {
                uris: vec!["file:///a".into(), "file:///b".into()],
                intent: Some(Intent::Copy),
            })
        );
    }

    #[test]
    fn gnome_decode_rejects() {
        for bytes in [
            &b""[..],
            b"copy",
            b"copy\n",
            b"move\nfile:///a",
            b"x-special/nautilus-clipboard\ncopy\nfile:///a",
            b"copy\nfile:///a\xff",
        ] {
            assert_eq!(GnomeCopiedFiles.decode(bytes), None, "{bytes:?}");
        }
    }

    #[test]
    fn registry_clipboard_formats() {
        let registry = Registry::clipboard();
        assert_eq!(
            registry.mimes(),
            ["x-special/gnome-copied-files", "text/uri-list"]
        );
        let offered = [
            "text/uri-list".to_string(),
            "x-special/gnome-copied-files".to_string(),
        ];
        assert_eq!(
            registry.known(&offered),
            ["x-special/gnome-copied-files", "text/uri-list"]
        );
        assert_eq!(Registry::default().mimes(), ["text/uri-list"]);
    }
}
