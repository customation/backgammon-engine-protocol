// SPDX-License-Identifier: MIT
//! JSON-RPC 2.0 message layer over the Content-Length framing (PROTOCOL.md §1).
//!
//! This is the transport-shape layer only: message parsing, response
//! construction, and a thread-safe framed writer. Dispatch and threading
//! belong to the engine/host binaries — they differ per implementation.

use std::io::{self, BufRead, Write};
use std::sync::{Arc, Mutex};

use serde::Deserialize;
use serde_json::{json, Value};

use crate::framing;

pub const JSONRPC_VERSION: &str = "2.0";

/// Standard JSON-RPC 2.0 error codes. Domain codes live in
/// [`crate::contract::error_codes`].
pub mod codes {
    pub const PARSE_ERROR: i64 = -32700;
    pub const INVALID_REQUEST: i64 = -32600;
    pub const METHOD_NOT_FOUND: i64 = -32601;
    pub const INVALID_PARAMS: i64 = -32602;
    pub const INTERNAL_ERROR: i64 = -32603;
}

/// One incoming request or notification (no `id` = notification).
#[derive(Debug, Clone, Deserialize)]
pub struct Incoming {
    pub jsonrpc: String,
    #[serde(default)]
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Option<Value>,
}

impl Incoming {
    pub fn is_notification(&self) -> bool {
        self.id.is_none()
    }
}

/// Read the next framed message. Outer `None` = clean EOF; inner `Err` =
/// the frame arrived but is not valid JSON-RPC (respond PARSE_ERROR).
pub fn read_message<R: BufRead>(
    reader: &mut R,
) -> io::Result<Option<Result<Incoming, serde_json::Error>>> {
    match framing::read_frame(reader)? {
        None => Ok(None),
        Some(body) => Ok(Some(serde_json::from_slice(&body))),
    }
}

pub fn success(id: &Value, result: Value) -> Value {
    json!({"jsonrpc": JSONRPC_VERSION, "id": id, "result": result})
}

pub fn error(id: Option<&Value>, code: i64, message: &str) -> Value {
    json!({
        "jsonrpc": JSONRPC_VERSION,
        "id": id.cloned().unwrap_or(Value::Null),
        "error": {"code": code, "message": message},
    })
}

pub fn notification(method: &str, params: Value) -> Value {
    json!({"jsonrpc": JSONRPC_VERSION, "method": method, "params": params})
}

/// Cloneable, thread-safe framed-message writer. Response and progress
/// writers on different threads share one sink so frames never interleave.
pub struct FrameSink<W: Write + Send>(Arc<Mutex<W>>);

impl<W: Write + Send> Clone for FrameSink<W> {
    fn clone(&self) -> Self {
        FrameSink(Arc::clone(&self.0))
    }
}

impl<W: Write + Send> FrameSink<W> {
    pub fn new(writer: W) -> Self {
        FrameSink(Arc::new(Mutex::new(writer)))
    }

    pub fn send(&self, message: &Value) -> io::Result<()> {
        let body = serde_json::to_vec(message)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        // A poisoned lock means another sender panicked between writes;
        // keep writing — the alternative is a wedged, silent server.
        let mut writer = self.0.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        framing::write_frame(&mut *writer, &body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn request_notification_and_eof() {
        let mut buffer = Vec::new();
        framing::write_frame(
            &mut buffer,
            br#"{"jsonrpc":"2.0","id":1,"method":"describe"}"#,
        )
        .unwrap();
        framing::write_frame(
            &mut buffer,
            br#"{"jsonrpc":"2.0","method":"cancel","params":{"id":1}}"#,
        )
        .unwrap();
        let mut cursor = Cursor::new(buffer);

        let request = read_message(&mut cursor).unwrap().unwrap().unwrap();
        assert_eq!(request.method, "describe");
        assert!(!request.is_notification());

        let cancel = read_message(&mut cursor).unwrap().unwrap().unwrap();
        assert!(cancel.is_notification());
        assert_eq!(cancel.params.unwrap()["id"], 1);

        assert!(read_message(&mut cursor).unwrap().is_none());
    }

    #[test]
    fn bad_json_is_inner_error_not_io_error() {
        let mut buffer = Vec::new();
        framing::write_frame(&mut buffer, b"{not json").unwrap();
        let mut cursor = Cursor::new(buffer);
        assert!(read_message(&mut cursor).unwrap().unwrap().is_err());
    }

    #[test]
    fn sink_writes_parseable_frames() {
        let sink = FrameSink::new(Vec::new());
        sink.send(&success(&json!(7), json!({"ok": true}))).unwrap();
        let buffer = Arc::try_unwrap(sink.0).unwrap().into_inner().unwrap();
        let mut cursor = Cursor::new(buffer);
        let body = framing::read_frame(&mut cursor).unwrap().unwrap();
        let value: Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["id"], 7);
        assert_eq!(value["result"]["ok"], true);
    }
}
