// SPDX-License-Identifier: MIT
//! Content-Length framing over arbitrary readers/writers (PROTOCOL.md §1).

use std::io::{self, BufRead, Write};

const CONTENT_LENGTH: &str = "content-length";
const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;

/// Read one framed JSON message. Returns None on clean EOF before a frame.
pub fn read_frame<R: BufRead>(reader: &mut R) -> io::Result<Option<Vec<u8>>> {
    let mut content_length: Option<usize> = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return if content_length.is_none() {
                Ok(None)
            } else {
                Err(io::Error::new(io::ErrorKind::UnexpectedEof, "EOF inside frame header"))
            };
        }
        let trimmed = line.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            if content_length.is_some() {
                break;
            }
            continue; // stray blank line between frames
        }
        if let Some((name, value)) = trimmed.split_once(':') {
            if name.trim().eq_ignore_ascii_case(CONTENT_LENGTH) {
                let length: usize = value.trim().parse().map_err(|_| {
                    io::Error::new(io::ErrorKind::InvalidData, "bad Content-Length")
                })?;
                if length > MAX_FRAME_BYTES {
                    return Err(io::Error::new(io::ErrorKind::InvalidData, "frame too large"));
                }
                content_length = Some(length);
            }
            // Unknown headers are ignored (forward compatibility).
        } else {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "malformed frame header"));
        }
    }
    let length = content_length.expect("loop breaks only with a length");
    let mut body = vec![0u8; length];
    io::Read::read_exact(reader, &mut body)?;
    Ok(Some(body))
}

/// Write one framed JSON message and flush.
pub fn write_frame<W: Write>(writer: &mut W, body: &[u8]) -> io::Result<()> {
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(body)?;
    writer.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn round_trip() {
        let mut buffer = Vec::new();
        write_frame(&mut buffer, br#"{"jsonrpc":"2.0"}"#).unwrap();
        write_frame(&mut buffer, b"second").unwrap();
        let mut cursor = Cursor::new(buffer);
        assert_eq!(read_frame(&mut cursor).unwrap().unwrap(), br#"{"jsonrpc":"2.0"}"#);
        assert_eq!(read_frame(&mut cursor).unwrap().unwrap(), b"second");
        assert!(read_frame(&mut cursor).unwrap().is_none());
    }

    #[test]
    fn eof_mid_header_is_error() {
        let mut cursor = Cursor::new(b"Content-Length: 5\r\n".to_vec());
        assert!(read_frame(&mut cursor).is_err());
    }
}
