//! RESP2 and RESP3 as Datardo's Redis connections write and read them (`console.reply`): a command as an array of bulk
//! strings, and each reply with every type kept apart (a simple string and a bulk one, a 64-bit integer and a double).
//! The reader takes the bytes as they arrive and gives each whole reply once, keeping at most 16 MB of the strings of
//! one reply and counting what it received. Ported from `src/engines/redis/resp.ts`.

use crate::error::EngineError;
use datardo_shared::json::{BigInt, Bytes};
use datardo_shared::typed_reply::TypedReply;

/// A reply as read, and how many bytes the server sent for it.
#[derive(Clone, PartialEq, Debug)]
pub struct ReadReply {
    /// The reply.
    pub reply: TypedReply,
    /// The bytes the server sent for it.
    pub bytes: u64,
}

/// The strings of one reply are kept up to 16 MB (`console.output`, Datardo's choice).
pub const KEPT_REPLY_BYTES: usize = 16 * 1024 * 1024;

/// A command as the server receives it: an array of bulk strings.
#[must_use]
pub fn encode_command(words: &[Bytes]) -> Vec<u8> {
    let mut out = format!("*{}\r\n", words.len()).into_bytes();
    for word in words {
        out.extend_from_slice(format!("${}\r\n", word.0.len()).as_bytes());
        out.extend_from_slice(&word.0);
        out.extend_from_slice(b"\r\n");
    }
    out
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ContainerKind {
    Array,
    Set,
    Push,
    Map,
    Attribute,
}

/// An aggregate being read: how many items it needs, and those read.
struct Frame {
    kind: ContainerKind,
    expected: usize,
    items: Vec<TypedReply>,
}

#[derive(Clone, Copy)]
enum BulkKind {
    Bulk,
    Error,
    Verbatim,
}

/// A string being read whose length is known: its kind, what is kept of it, and how many bytes are still to come.
struct Bulk {
    kind: BulkKind,
    kept: Vec<u8>,
    remaining: usize,
}

fn double_of(text: &str) -> f64 {
    match text {
        "inf" | "+inf" => f64::INFINITY,
        "-inf" => f64::NEG_INFINITY,
        "nan" => f64::NAN,
        _ => text.trim().parse::<f64>().unwrap_or(f64::NAN),
    }
}

fn container_reply(frame: Frame) -> TypedReply {
    match frame.kind {
        ContainerKind::Array => TypedReply::Array { items: frame.items },
        ContainerKind::Set => TypedReply::Set { items: frame.items },
        ContainerKind::Push => TypedReply::Push { items: frame.items },
        ContainerKind::Map | ContainerKind::Attribute => {
            let mut entries = Vec::with_capacity(frame.items.len() / 2);
            let mut items = frame.items.into_iter();
            while let (Some(key), Some(value)) = (items.next(), items.next()) {
                entries.push((key, value));
            }
            TypedReply::Map { entries }
        }
    }
}

fn bulk_reply(kind: BulkKind, bytes: Vec<u8>) -> TypedReply {
    match kind {
        BulkKind::Bulk => TypedReply::Bulk { bytes: Bytes(bytes) },
        BulkKind::Error => TypedReply::Error { message: String::from_utf8_lossy(&bytes).into_owned() },
        BulkKind::Verbatim => {
            let text = String::from_utf8_lossy(&bytes);
            TypedReply::Verbatim { format: text.chars().take(3).collect(), text: text.chars().skip(4).collect() }
        }
    }
}

fn container_of(kind: u8) -> Option<ContainerKind> {
    match kind {
        b'*' => Some(ContainerKind::Array),
        b'~' => Some(ContainerKind::Set),
        b'>' => Some(ContainerKind::Push),
        b'%' => Some(ContainerKind::Map),
        b'|' => Some(ContainerKind::Attribute),
        _ => None,
    }
}

fn bulk_of(kind: u8) -> Option<BulkKind> {
    match kind {
        b'$' => Some(BulkKind::Bulk),
        b'!' => Some(BulkKind::Error),
        b'=' => Some(BulkKind::Verbatim),
        _ => None,
    }
}

fn unreadable(kind: u8) -> EngineError {
    EngineError::new(format!("The server sent a reply of an unknown type: {}", char::from(kind)))
}

/// A length or a count of a reply; negative for none.
fn length_of(kind: u8, text: &str) -> Result<i64, EngineError> {
    text.trim().parse::<i64>().map_err(|_| unreadable(kind))
}

/// Reads replies from the bytes of a connection, as they arrive.
#[derive(Default)]
pub struct RespReader {
    buffer: Vec<u8>,
    stack: Vec<Frame>,
    bulk: Option<Bulk>,
    /// Bytes received for the reply being read, and bytes of its strings kept.
    received: i64,
    kept: usize,
    done: Vec<ReadReply>,
}

impl RespReader {
    /// A reader that has read nothing.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Takes the bytes that arrived and gives the replies they complete, in order.
    ///
    /// # Errors
    /// When the server sent a type of reply RESP does not have: the connection cannot be read any further.
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<ReadReply>, EngineError> {
        self.buffer.extend_from_slice(chunk);
        let mut offset = 0;
        loop {
            let next = if self.bulk.is_some() { self.read_bulk(offset) } else { self.read_line(offset)? };
            match next {
                Some(after) => offset = after,
                None => break,
            }
        }
        #[allow(clippy::cast_possible_wrap)]
        {
            self.received += offset as i64;
        }
        self.buffer.drain(..offset);
        Ok(std::mem::take(&mut self.done))
    }

    /// Reads what is left of the string being read; the offset after it, or `None` when more bytes are needed.
    fn read_bulk(&mut self, offset: usize) -> Option<usize> {
        let bulk = self.bulk.as_mut()?;
        if bulk.remaining > 0 {
            let taken = bulk.remaining.min(self.buffer.len() - offset);
            if taken == 0 {
                return None;
            }
            let room = KEPT_REPLY_BYTES.saturating_sub(self.kept);
            let keep = room.min(taken);
            if keep > 0 {
                bulk.kept.extend_from_slice(&self.buffer[offset..offset + keep]);
                self.kept += keep;
            }
            bulk.remaining -= taken;
            return Some(offset + taken);
        }
        if self.buffer.len() - offset < 2 {
            return None;
        }
        let bulk = self.bulk.take()?;
        self.deliver(bulk_reply(bulk.kind, bulk.kept), offset + 2);
        Some(offset + 2)
    }

    /// Reads one line of a type; the offset after it, or `None` when its end has not arrived.
    fn read_line(&mut self, offset: usize) -> Result<Option<usize>, EngineError> {
        let Some(end) = self.buffer[offset..].windows(2).position(|pair| pair == b"\r\n").map(|at| offset + at) else {
            return Ok(None);
        };
        let kind = self.buffer[offset];
        let text = String::from_utf8_lossy(&self.buffer[offset + 1..end]).into_owned();
        let after = end + 2;
        self.read_type(kind, &text, after)?;
        Ok(Some(after))
    }

    fn read_type(&mut self, kind: u8, text: &str, after: usize) -> Result<(), EngineError> {
        if let Some(container) = container_of(kind) {
            let count = length_of(kind, text)?;
            let Ok(count) = usize::try_from(count) else {
                self.deliver(TypedReply::Null, after);
                return Ok(());
            };
            let expected =
                if matches!(container, ContainerKind::Map | ContainerKind::Attribute) { count * 2 } else { count };
            self.stack.push(Frame { kind: container, expected, items: Vec::new() });
            self.complete_frames(after);
            return Ok(());
        }
        if let Some(bulk) = bulk_of(kind) {
            let length = length_of(kind, text)?;
            match usize::try_from(length) {
                Ok(remaining) => self.bulk = Some(Bulk { kind: bulk, kept: Vec::new(), remaining }),
                Err(_) => self.deliver(TypedReply::Null, after),
            }
            return Ok(());
        }
        let scalar = Self::scalar(kind, text)?;
        self.deliver(scalar, after);
        Ok(())
    }

    fn scalar(kind: u8, text: &str) -> Result<TypedReply, EngineError> {
        Ok(match kind {
            b'+' => TypedReply::Simple { text: text.to_owned() },
            b'-' => TypedReply::Error { message: text.to_owned() },
            b':' => TypedReply::Integer { value: BigInt(text.trim().parse::<i128>().map_err(|_| unreadable(kind))?) },
            b'_' => TypedReply::Null,
            b'#' => TypedReply::Boolean { value: text == "t" },
            b',' => TypedReply::Double { value: double_of(text) },
            b'(' => TypedReply::BigNumber { digits: text.to_owned() },
            _ => return Err(unreadable(kind)),
        })
    }

    /// Adds a value to the aggregate being read, or gives it as a whole reply.
    fn deliver(&mut self, value: TypedReply, after: usize) {
        #[allow(clippy::cast_possible_wrap)]
        let after = after as i64;
        match self.stack.last_mut() {
            None => {
                let bytes = u64::try_from(self.received + after).unwrap_or(0);
                self.done.push(ReadReply { reply: value, bytes });
                self.received = -after;
                self.kept = 0;
            }
            Some(top) => {
                top.items.push(value);
                #[allow(clippy::cast_sign_loss, clippy::cast_possible_truncation)]
                self.complete_frames(after as usize);
            }
        }
    }

    /// Closes the aggregates that have all their items; an attribute is read and left out, as RESP3 allows.
    fn complete_frames(&mut self, after: usize) {
        let complete = self.stack.last().is_some_and(|top| top.items.len() >= top.expected);
        if !complete {
            return;
        }
        if let Some(top) = self.stack.pop()
            && top.kind != ContainerKind::Attribute
        {
            self.deliver(container_reply(top), after);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_all(reader: &mut RespReader, bytes: &[u8]) -> Vec<ReadReply> {
        reader.push(bytes).unwrap_or_default()
    }

    mod console_reply {
        use super::*;

        #[test]
        fn writes_a_command_as_an_array_of_bulk_strings() {
            let command = encode_command(&[Bytes::from_text("SET"), Bytes(vec![0xff, 0])]);
            assert_eq!(command, b"*2\r\n$3\r\nSET\r\n$2\r\n\xff\x00\r\n".to_vec());
        }

        #[test]
        fn keeps_every_type_apart() {
            let mut reader = RespReader::new();
            let replies = read_all(
                &mut reader,
                b"+OK\r\n$3\r\nabc\r\n:-12\r\n,1.5\r\n,inf\r\n#t\r\n(123456789012345678901234567890\r\n_\r\n$-1\r\n=8\r\ntxt:abcd\r\n-ERR bad\r\n",
            );
            let kinds: Vec<TypedReply> = replies.into_iter().map(|read| read.reply).collect();
            assert_eq!(
                kinds,
                vec![
                    TypedReply::Simple { text: "OK".into() },
                    TypedReply::Bulk { bytes: Bytes::from_text("abc") },
                    TypedReply::Integer { value: BigInt(-12) },
                    TypedReply::Double { value: 1.5 },
                    TypedReply::Double { value: f64::INFINITY },
                    TypedReply::Boolean { value: true },
                    TypedReply::BigNumber { digits: "123456789012345678901234567890".into() },
                    TypedReply::Null,
                    TypedReply::Null,
                    TypedReply::Verbatim { format: "txt".into(), text: "abcd".into() },
                    TypedReply::Error { message: "ERR bad".into() },
                ]
            );
        }

        #[test]
        fn reads_aggregates_split_anywhere_and_counts_their_bytes() {
            let whole: &[u8] =
                b"%2\r\n+a\r\n*2\r\n:1\r\n:2\r\n+b\r\n~1\r\n$1\r\nx\r\n|1\r\n+k\r\n+v\r\n+r\r\n>2\r\n+p\r\n+q\r\n";
            let mut reader = RespReader::new();
            let mut replies = Vec::new();
            for byte in whole {
                replies.extend(read_all(&mut reader, &[*byte]));
            }
            assert_eq!(replies.len(), 3);
            assert_eq!(
                replies[0].reply,
                TypedReply::Map {
                    entries: vec![
                        (
                            TypedReply::Simple { text: "a".into() },
                            TypedReply::Array {
                                items: vec![
                                    TypedReply::Integer { value: BigInt(1) },
                                    TypedReply::Integer { value: BigInt(2) }
                                ]
                            }
                        ),
                        (
                            TypedReply::Simple { text: "b".into() },
                            TypedReply::Set { items: vec![TypedReply::Bulk { bytes: Bytes::from_text("x") }] }
                        ),
                    ]
                }
            );
            assert_eq!(replies[0].bytes, 35);
            // The attribute is read and left out.
            assert_eq!(replies[1].reply, TypedReply::Simple { text: "r".into() });
            assert_eq!(replies[1].bytes, 16);
            assert!(matches!(replies[2].reply, TypedReply::Push { .. }));
            assert_eq!(replies.iter().map(|read| read.bytes).sum::<u64>(), whole.len() as u64);
        }

        #[test]
        fn keeps_at_most_16_mb_of_a_reply_and_counts_all_it_received() {
            let length = KEPT_REPLY_BYTES + 10;
            let mut bytes = format!("${length}\r\n").into_bytes();
            bytes.extend(std::iter::repeat_n(b'a', length));
            bytes.extend_from_slice(b"\r\n");
            let mut reader = RespReader::new();
            let replies = read_all(&mut reader, &bytes);
            assert_eq!(replies.len(), 1);
            assert_eq!(replies[0].bytes, bytes.len() as u64);
            assert!(matches!(&replies[0].reply, TypedReply::Bulk { bytes } if bytes.0.len() == KEPT_REPLY_BYTES));
        }

        #[test]
        fn refuses_a_type_it_does_not_know() {
            let mut reader = RespReader::new();
            assert!(reader.push(b"?what\r\n").is_err());
        }
    }
}
