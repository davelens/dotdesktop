//! Transfer formats (RUST.md "Adapters: transfer formats"): one MIME type each, decode and
//! encode. The same formats serve drag and drop now and the clipboard in M4.

/// The data of a transfer: raw URIs, no percent-decoding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transfer {
    pub uris: Vec<String>,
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
        (!uris.is_empty()).then_some(Transfer { uris })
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

/// The known formats in priority order.
pub struct Registry(Vec<Box<dyn TransferFormat>>);

impl Default for Registry {
    fn default() -> Registry {
        Registry(vec![Box::new(UriList)])
    }
}

impl Registry {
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
}
