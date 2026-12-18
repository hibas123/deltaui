//! Local Wayland and X11 file offers. Unix paths need not be UTF-8.
use std::{ffi::OsString, os::unix::ffi::OsStringExt, path::PathBuf};

pub(crate) fn parse_uri_list(list: &str) -> Vec<PathBuf> {
    list.lines()
        .map(str::trim)
        .filter_map(|line| {
            let rest = line.strip_prefix("file://")?;
            let (host, path) = rest.split_at(rest.find('/')?);
            if !(host.is_empty() || host.eq_ignore_ascii_case("localhost"))
                || path.contains(['?', '#'])
            {
                return None;
            }
            let mut input = path.bytes();
            let mut out = Vec::with_capacity(path.len());
            while let Some(byte) = input.next() {
                let byte = if byte == b'%' {
                    let hi = (input.next()? as char).to_digit(16)?;
                    let lo = (input.next()? as char).to_digit(16)?;
                    let decoded = (hi * 16 + lo) as u8;
                    if decoded == b'/' {
                        return None;
                    }
                    decoded
                } else {
                    byte
                };
                if byte == 0 {
                    return None;
                }
                out.push(byte);
            }
            Some(PathBuf::from(OsString::from_vec(out)))
        })
        .collect()
}

pub(crate) fn uri_list(paths: &[PathBuf]) -> Option<String> {
    if paths.is_empty() {
        return None;
    }
    let mut list = String::new();
    for path in paths {
        let path = std::path::absolute(path).ok()?;
        list.push_str("file://");
        list.push_str(&percent_encode(path.as_os_str().as_encoded_bytes()));
        list.push_str("\r\n");
    }
    Some(list)
}

fn percent_encode(path: &[u8]) -> String {
    let mut out = String::with_capacity(path.len());
    for &byte in path {
        if byte.is_ascii_alphanumeric() || b"/-_.~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn multiple_paths_use_absolute_local_uris_without_splitting_names() {
        let paths = [PathBuf::from("a b#%"), PathBuf::from("/tmp/new\nline")];
        let list = uri_list(&paths).unwrap();
        assert_eq!(list.matches("\r\n").count(), 2);
        assert_eq!(
            parse_uri_list(&list),
            paths.map(|p| std::path::absolute(p).unwrap())
        );
        assert!(uri_list(&[]).is_none());
    }

    #[test]
    fn encodes_paths_round_trip() {
        let path = "/home/ada/My Notes (1)/aä#.txt";
        let encoded = percent_encode(path.as_bytes());
        assert_eq!(encoded, "/home/ada/My%20Notes%20%281%29/a%C3%A4%23.txt");
        assert_eq!(
            parse_uri_list(&format!("file://{encoded}\r\n")),
            [PathBuf::from(path)]
        );
    }

    #[test]
    fn parses_uri_lists() {
        let list = "# comment\r\nfile:///home/ada/My%20Notes.txt\r\nfile://localhost/tmp/a%C3%A4.png\r\nhttps://example.com/x\r\n";
        assert_eq!(
            parse_uri_list(list),
            [
                PathBuf::from("/home/ada/My Notes.txt"),
                PathBuf::from("/tmp/aä.png")
            ]
        );
    }

    #[test]
    fn rejects_nonlocal_and_malformed_uris_and_preserves_bytes() {
        let path = b"/tmp/one\xff #\n";
        let uri = format!("file://{}", percent_encode(path));
        assert_eq!(parse_uri_list(&uri)[0].as_os_str().as_encoded_bytes(), path);
        for bad in [
            "file://other/tmp/a",
            "file:///tmp/%",
            "file:///tmp/%00",
            "file:///tmp/%2F",
            "file:///tmp/%aä",
            "file:///tmp/file#fragment",
        ] {
            assert!(parse_uri_list(bad).is_empty());
        }
    }
}
