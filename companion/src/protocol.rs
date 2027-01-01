//! The messages of `docs/protocol.md` and their framing.

use std::io::{self, Read, Write};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::error::{BAD_REQUEST, Error};

pub const PROTOCOL: u32 = 1;
const MAX_INCOMING: usize = 64 * 1024 * 1024;

#[derive(Debug, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum Request {
    Hello,
    PickOpen(Pick),
    PickSave(Pick),
    Confirm(Confirm),
    Read { path: String },
    Write(Chunk),
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pick {
    #[serde(default)]
    pub types: Vec<FileType>,
    #[serde(default)]
    pub exclude_accept_all_option: bool,
    #[serde(default)]
    pub multiple: bool,
    pub suggested_name: Option<String>,
    pub start_in: Option<StartIn>,
}

#[derive(Debug, Deserialize)]
pub struct FileType {
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub extensions: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub enum StartIn {
    Folder(String),
    Path { path: String },
}

#[derive(Debug, Deserialize)]
pub struct Confirm {
    pub origin: String,
    pub name: String,
    pub mode: Access,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Access {
    Read,
    Readwrite,
}

#[derive(Debug, Deserialize)]
pub struct Chunk {
    pub path: String,
    pub origin: String,
    pub data: String,
    pub last: bool,
}

const OPERATIONS: [&str; 6] = ["hello", "pickOpen", "pickSave", "confirm", "read", "write"];

pub struct Message {
    pub id: Value,
    pub is_write: bool,
    pub request: Result<Request, Error>,
}

/// Returns `None` when the message has no id to answer.
pub fn parse(bytes: &[u8]) -> Option<Message> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    let id = value.get("id").filter(|id| !id.is_null())?.clone();
    let op = value.get("op").and_then(Value::as_str).unwrap_or_default();
    let is_write = op == "write";
    let known = OPERATIONS.contains(&op);
    let request = Request::deserialize(value).map_err(|_| match known {
        true => BAD_REQUEST,
        false => Error::new("NotSupportedError", "The operation is not supported."),
    });
    Some(Message {
        id,
        is_write,
        request,
    })
}

/// Reads one message. Returns `None` at the end of the input, also in the middle of a message.
pub fn read_frame(input: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut length = [0; 4];
    match input.read_exact(&mut length) {
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        other => other?,
    }
    let length = u32::from_ne_bytes(length) as usize;
    if length > MAX_INCOMING {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut message = Vec::new();
    input.take(length as u64).read_to_end(&mut message)?;
    Ok((message.len() == length).then_some(message))
}

fn write_frame(output: &mut impl Write, message: &[u8]) -> io::Result<()> {
    output.write_all(&(message.len() as u32).to_ne_bytes())?;
    output.write_all(message)?;
    output.flush()
}

pub fn reply(id: &Value, reply: Result<Value, Error>) {
    match reply {
        Ok(result) => send(json!({ "id": id, "result": result })),
        Err(error) => send(json!({ "id": id, "error": error })),
    }
}

pub fn data(id: &Value, data: &str) {
    send(json!({ "id": id, "data": data }));
}

fn send(message: Value) {
    // The lock keeps the messages of different threads apart. A failure means that Firefox
    // closed the pipe, and the closed stdin then ends the program.
    let _ = write_frame(&mut io::stdout().lock(), message.to_string().as_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_round_trip() {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, b"one").unwrap();
        write_frame(&mut bytes, b"two").unwrap();
        bytes.extend(9u32.to_ne_bytes());
        bytes.extend(b"cut");
        let mut input = bytes.as_slice();
        assert_eq!(read_frame(&mut input).unwrap().unwrap(), b"one");
        assert_eq!(read_frame(&mut input).unwrap().unwrap(), b"two");
        assert_eq!(read_frame(&mut input).unwrap(), None);
    }

    #[test]
    fn refuses_a_message_over_the_limit() {
        let bytes = (MAX_INCOMING as u32 + 1).to_ne_bytes();
        assert!(read_frame(&mut bytes.as_slice()).is_err());
    }

    #[test]
    fn keeps_the_id_of_a_bad_request() {
        let error = |text: &str| parse(text.as_bytes()).unwrap().request.unwrap_err().name;
        assert_eq!(error(r#"{"id":1,"op":"format"}"#), "NotSupportedError");
        assert_eq!(error(r#"{"id":1,"op":"read"}"#), "DataError");
        assert_eq!(
            error(r#"{"id":1,"op":"confirm","origin":"a","name":"b","mode":"all"}"#),
            "DataError"
        );
        assert!(parse(b"{\"id\":1,").is_none());
        assert!(parse(br#"{"op":"hello"}"#).is_none());
    }
}
