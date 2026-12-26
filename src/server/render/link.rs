//! Encodes a cell's hyperlink as an OSC 8 sequence.

use crate::term::Link;

/// Ends the open link. SGR 0 does not.
pub(super) const CLOSE: &[u8] = b"\x1b]8;;\x1b\\";

const MAX_ID: usize = 250;
const MAX_URI: usize = 2083;

/// The sequence that opens `link`, or `None` for one that is not sent.
pub(super) fn open(link: &Link) -> Option<Vec<u8>> {
    let (id, uri) = (link.id(), link.uri());
    if uri.is_empty() || uri.len() > MAX_URI || id.len() > MAX_ID {
        return None;
    }
    // C1 controls too: U+009C would end the sequence early.
    if id.chars().chain(uri.chars()).any(char::is_control) {
        return None;
    }
    Some(
        [
            b"\x1b]8;id=",
            id.as_bytes(),
            b";",
            uri.as_bytes(),
            b"\x1b\\",
        ]
        .concat(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_sent_with_its_id_and_uri() {
        let got = open(&Link::new("a", "https://example.com/?x;y"));
        assert_eq!(
            got.as_deref(),
            Some(&b"\x1b]8;id=a;https://example.com/?x;y\x1b\\"[..])
        );
    }

    #[test]
    fn the_longest_id_and_uri_are_sent() {
        let link = Link::new(&"i".repeat(MAX_ID), &"u".repeat(MAX_URI));
        assert!(open(&link).is_some());
    }

    #[test]
    fn an_empty_or_oversized_link_is_not_sent() {
        assert_eq!(open(&Link::new("a", "")), None);
        assert_eq!(open(&Link::new("a", &"u".repeat(MAX_URI + 1))), None);
        assert_eq!(open(&Link::new(&"i".repeat(MAX_ID + 1), "u")), None);
    }

    #[test]
    fn a_link_with_a_control_character_is_not_sent() {
        for control in ['\x07', '\x1b', '\x7f', '\u{9c}'] {
            let text = format!("a{control}b");
            assert_eq!(open(&Link::new(&text, "u")), None, "id {control:?}");
            assert_eq!(open(&Link::new("a", &text)), None, "uri {control:?}");
        }
    }
}
