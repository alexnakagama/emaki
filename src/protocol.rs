//! Messages between a client and the server over their socket. Each is a `u32`
//! little-endian payload length, a `u8` tag and the payload.

pub mod dir;
pub mod name;

use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;

use crate::term::{CellSize, Size};

/// The version of this protocol. Both ends must have the same one.
pub const VERSION: u32 = 6;

/// The name of the server's socket in [`dir::runtime_dir`].
pub const SOCKET: &str = "socket";

/// The largest payload either end sends or accepts.
const MAX_PAYLOAD: usize = 16 << 20;

/// A program to run in the pane a command opens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    /// The program and its arguments, so never empty.
    pub argv: Vec<String>,
    /// The directory it starts in.
    pub cwd: PathBuf,
    /// Whether its pane stays once it has ended.
    pub keep: bool,
}

/// What a client tells the server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClientMsg {
    /// The first message: the client's version, its terminal's size and whether
    /// to detach the clients already there.
    Hello {
        version: u32,
        size: Size,
        takeover: bool,
    },
    /// Bytes read from the client's terminal.
    Input(Vec<u8>),
    /// The client's terminal has this size now.
    Resize(Size),
    /// The last frame was written, so the next one can be sent.
    Ack,
    /// End the session. May be sent in place of [`Self::Hello`].
    Kill,
    /// A cell of the client's terminal has this size now, in pixels.
    Cell(CellSize),
    /// Run a command by name, answered by [`ServerMsg::Ran`]. Sent in place of
    /// [`Self::Hello`].
    Run {
        command: String,
        launch: Option<Launch>,
    },
}

/// What the server tells a client.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerMsg {
    /// The first message: the server's version.
    Version(u32),
    /// Bytes to write to the client's terminal.
    Frame(Vec<u8>),
    /// The client was let go; the session goes on.
    Detached,
    /// The session has ended.
    Exited,
    /// What came of a [`ClientMsg::Run`], with why it failed.
    Ran(Result<(), String>),
}

impl ClientMsg {
    pub fn write(&self, to: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Hello {
                version,
                size,
                takeover,
            } => {
                let mut payload = version.to_le_bytes().to_vec();
                payload.extend(encode_size(*size));
                payload.push(u8::from(*takeover));
                write_message(to, 0, &payload)
            }
            Self::Input(bytes) => write_message(to, 1, bytes),
            Self::Resize(size) => write_message(to, 2, &encode_size(*size)),
            Self::Ack => write_message(to, 3, &[]),
            Self::Kill => write_message(to, 4, &[]),
            Self::Cell(cell) => write_message(to, 5, &encode_cell(*cell)),
            Self::Run { command, launch } => {
                write_message(to, 6, &encode_run(command, launch.as_ref())?)
            }
        }
    }

    /// Returns `None` if the stream ended between two messages.
    pub fn read(from: &mut impl Read) -> io::Result<Option<Self>> {
        let Some((tag, payload)) = read_message(from)? else {
            return Ok(None);
        };
        let message = match tag {
            0 => {
                let [a, b, c, d, e, f, g, h, takeover] = exact::<9>(&payload)?;
                Self::Hello {
                    version: u32::from_le_bytes([a, b, c, d]),
                    size: decode_size([e, f, g, h]),
                    takeover: match takeover {
                        0 => false,
                        1 => true,
                        _ => return Err(invalid("takeover is neither 0 nor 1")),
                    },
                }
            }
            1 => Self::Input(payload),
            2 => Self::Resize(decode_size(exact(&payload)?)),
            3 => {
                let [] = exact(&payload)?;
                Self::Ack
            }
            4 => {
                let [] = exact(&payload)?;
                Self::Kill
            }
            5 => Self::Cell(decode_cell(exact(&payload)?)),
            6 => decode_run(&payload)?,
            _ => return Err(invalid("unknown message tag")),
        };
        Ok(Some(message))
    }
}

impl ServerMsg {
    pub fn write(&self, to: &mut impl Write) -> io::Result<()> {
        match self {
            Self::Version(version) => write_message(to, 0, &version.to_le_bytes()),
            Self::Frame(bytes) => write_message(to, 1, bytes),
            Self::Detached => write_message(to, 2, &[]),
            Self::Exited => write_message(to, 3, &[]),
            Self::Ran(Ok(())) => write_message(to, 4, &[0]),
            Self::Ran(Err(error)) => write_message(to, 4, &[&[1], error.as_bytes()].concat()),
        }
    }

    /// Returns `None` if the stream ended between two messages.
    pub fn read(from: &mut impl Read) -> io::Result<Option<Self>> {
        let Some((tag, payload)) = read_message(from)? else {
            return Ok(None);
        };
        let message = match tag {
            0 => Self::Version(u32::from_le_bytes(exact(&payload)?)),
            1 => Self::Frame(payload),
            2 => {
                let [] = exact(&payload)?;
                Self::Detached
            }
            3 => {
                let [] = exact(&payload)?;
                Self::Exited
            }
            4 => match payload.split_first() {
                Some((0, [])) => Self::Ran(Ok(())),
                Some((1, error)) => Self::Ran(Err(decode_text(error)?)),
                _ => return Err(invalid("not a result")),
            },
            _ => return Err(invalid("unknown message tag")),
        };
        Ok(Some(message))
    }
}

/// Writes one message with a single `write_all`.
fn write_message(to: &mut impl Write, tag: u8, payload: &[u8]) -> io::Result<()> {
    if payload.len() > MAX_PAYLOAD {
        return Err(invalid("message too long"));
    }
    let mut message = Vec::with_capacity(5 + payload.len());
    // Fits: at most `MAX_PAYLOAD`.
    message.extend((payload.len() as u32).to_le_bytes());
    message.push(tag);
    message.extend_from_slice(payload);
    to.write_all(&message)
}

fn read_message(from: &mut impl Read) -> io::Result<Option<(u8, Vec<u8>)>> {
    let mut header = [0; 5];
    // The first byte is read alone, to tell a clean end from a cut message.
    loop {
        match from.read(&mut header[..1]) {
            Ok(0) => return Ok(None),
            Ok(_) => break,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    from.read_exact(&mut header[1..])?;
    let [a, b, c, d, tag] = header;
    let len = u32::from_le_bytes([a, b, c, d]) as usize;
    if len > MAX_PAYLOAD {
        return Err(invalid("message too long"));
    }
    let mut payload = vec![0; len];
    from.read_exact(&mut payload)?;
    Ok(Some((tag, payload)))
}

fn encode_size(size: Size) -> [u8; 4] {
    let [a, b] = size.cols.to_le_bytes();
    let [c, d] = size.rows.to_le_bytes();
    [a, b, c, d]
}

fn decode_size([a, b, c, d]: [u8; 4]) -> Size {
    Size {
        cols: u16::from_le_bytes([a, b]),
        rows: u16::from_le_bytes([c, d]),
    }
}

fn encode_cell(cell: CellSize) -> [u8; 4] {
    let [a, b] = cell.width.to_le_bytes();
    let [c, d] = cell.height.to_le_bytes();
    [a, b, c, d]
}

fn decode_cell([a, b, c, d]: [u8; 4]) -> CellSize {
    CellSize {
        width: u16::from_le_bytes([a, b]),
        height: u16::from_le_bytes([c, d]),
    }
}

/// The parts of a [`ClientMsg::Run`], each behind its `u32` little-endian
/// length: the command, then with a launch the directory, a byte that is 1 to
/// keep the pane and each argument.
fn encode_run(command: &str, launch: Option<&Launch>) -> io::Result<Vec<u8>> {
    let mut parts = vec![command.as_bytes()];
    if let Some(launch) = launch {
        parts.push(launch.cwd.as_os_str().as_bytes());
        parts.push(if launch.keep { &[1] } else { &[0] });
        parts.extend(launch.argv.iter().map(String::as_bytes));
    }
    let mut payload = Vec::new();
    for part in parts {
        let len = u32::try_from(part.len()).map_err(|_| invalid("message too long"))?;
        payload.extend(len.to_le_bytes());
        payload.extend_from_slice(part);
    }
    Ok(payload)
}

fn decode_run(mut payload: &[u8]) -> io::Result<ClientMsg> {
    let mut parts = Vec::new();
    while !payload.is_empty() {
        let cut = || invalid("cut part");
        let (len, rest) = payload.split_first_chunk().ok_or_else(cut)?;
        let len = u32::from_le_bytes(*len) as usize;
        let (part, rest) = rest.split_at_checked(len).ok_or_else(cut)?;
        parts.push(part);
        payload = rest;
    }
    let (command, launch) = match parts.as_slice() {
        [command] => (command, None),
        [command, cwd, keep, argv @ ..] if !argv.is_empty() => {
            let keep = match keep {
                [0] => false,
                [1] => true,
                _ => return Err(invalid("not a flag")),
            };
            let argv = argv.iter().map(|arg| decode_text(arg));
            let launch = Launch {
                argv: argv.collect::<io::Result<_>>()?,
                cwd: OsString::from_vec(cwd.to_vec()).into(),
                keep,
            };
            (command, Some(launch))
        }
        _ => return Err(invalid("wrong number of parts")),
    };
    Ok(ClientMsg::Run {
        command: decode_text(command)?,
        launch,
    })
}

fn decode_text(bytes: &[u8]) -> io::Result<String> {
    String::from_utf8(bytes.to_vec()).map_err(|_| invalid("not UTF-8"))
}

/// The payload of a message whose length is fixed.
fn exact<const N: usize>(payload: &[u8]) -> io::Result<[u8; N]> {
    payload
        .try_into()
        .map_err(|_| invalid("wrong message length"))
}

fn invalid(reason: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, reason)
}

#[cfg(test)]
mod tests {
    use std::io::ErrorKind;

    use super::*;

    const SIZE: Size = Size {
        cols: 300,
        rows: 50,
    };

    fn kind<T: std::fmt::Debug>(result: io::Result<T>) -> ErrorKind {
        result.unwrap_err().kind()
    }

    #[test]
    fn client_messages_survive_the_round_trip() {
        let messages = [
            ClientMsg::Hello {
                version: VERSION,
                size: SIZE,
                takeover: false,
            },
            ClientMsg::Hello {
                version: VERSION,
                size: SIZE,
                takeover: true,
            },
            ClientMsg::Input(b"hello\r".to_vec()),
            ClientMsg::Resize(SIZE),
            ClientMsg::Ack,
            ClientMsg::Kill,
            ClientMsg::Cell(CellSize {
                width: 300,
                height: 20,
            }),
            ClientMsg::Run {
                command: "split-right".into(),
                launch: None,
            },
            ClientMsg::Run {
                command: "open".into(),
                launch: Some(Launch {
                    argv: vec!["printf".into(), String::new(), "año".into()],
                    // Not UTF-8, as a directory's name may be.
                    cwd: OsString::from_vec(b"/tmp/\xff".to_vec()).into(),
                    keep: false,
                }),
            },
            ClientMsg::Run {
                command: "open".into(),
                launch: Some(Launch {
                    argv: vec!["true".into()],
                    cwd: "/".into(),
                    keep: true,
                }),
            },
        ];
        let mut stream = Vec::new();
        for message in &messages {
            message.write(&mut stream).unwrap();
        }
        let mut from = stream.as_slice();
        for message in messages {
            assert_eq!(ClientMsg::read(&mut from).unwrap(), Some(message));
        }
        assert_eq!(ClientMsg::read(&mut from).unwrap(), None);
    }

    #[test]
    fn server_messages_survive_the_round_trip() {
        let messages = [
            ServerMsg::Version(VERSION),
            ServerMsg::Frame(b"\x1b[H".to_vec()),
            ServerMsg::Detached,
            ServerMsg::Exited,
            ServerMsg::Ran(Ok(())),
            ServerMsg::Ran(Err("no room for another pane".into())),
            ServerMsg::Ran(Err(String::new())),
        ];
        let mut stream = Vec::new();
        for message in &messages {
            message.write(&mut stream).unwrap();
        }
        let mut from = stream.as_slice();
        for message in messages {
            assert_eq!(ServerMsg::read(&mut from).unwrap(), Some(message));
        }
        assert_eq!(ServerMsg::read(&mut from).unwrap(), None);
    }

    #[test]
    fn a_cut_message_is_not_a_clean_end() {
        let mut stream = Vec::new();
        ClientMsg::Resize(SIZE).write(&mut stream).unwrap();
        for len in 1..stream.len() {
            let read = ClientMsg::read(&mut &stream[..len]);
            assert_eq!(kind(read), ErrorKind::UnexpectedEof, "{len} bytes");
        }
    }

    #[test]
    fn unknown_tags_are_refused() {
        let stream = [0, 0, 0, 0, 9];
        assert_eq!(
            kind(ClientMsg::read(&mut &stream[..])),
            ErrorKind::InvalidData
        );
        assert_eq!(
            kind(ServerMsg::read(&mut &stream[..])),
            ErrorKind::InvalidData
        );
    }

    #[test]
    fn a_takeover_byte_other_than_0_or_1_is_refused() {
        let mut stream = Vec::new();
        let hello = ClientMsg::Hello {
            version: VERSION,
            size: SIZE,
            takeover: true,
        };
        hello.write(&mut stream).unwrap();
        *stream.last_mut().unwrap() = 2;
        assert_eq!(
            kind(ClientMsg::read(&mut stream.as_slice())),
            ErrorKind::InvalidData
        );
    }

    #[test]
    fn a_malformed_run_is_refused() {
        fn part(bytes: &[u8]) -> Vec<u8> {
            [&(bytes.len() as u32).to_le_bytes(), bytes].concat()
        }
        let payloads = [
            Vec::new(),
            // A directory and no program.
            [part(b"open"), part(b"/")].concat(),
            // Cut in a length and in a part.
            vec![1, 0],
            vec![5, 0, 0, 0, b'o'],
            part(b"\xff"),
            // A flag and no program.
            [part(b"open"), part(b"/"), part(&[1])].concat(),
            // Not a flag.
            [part(b"open"), part(b"/"), part(&[2]), part(b"sh")].concat(),
            [part(b"open"), part(b"/"), part(b""), part(b"sh")].concat(),
            [part(b"open"), part(b"/"), part(&[0]), part(b"\xff")].concat(),
        ];
        for payload in payloads {
            let mut stream = Vec::new();
            write_message(&mut stream, 6, &payload).unwrap();
            let read = ClientMsg::read(&mut stream.as_slice());
            assert_eq!(kind(read), ErrorKind::InvalidData, "{payload:?}");
        }
        for payload in [&[][..], &[0, 0], &[2], &[1, 0xff]] {
            let mut stream = Vec::new();
            write_message(&mut stream, 4, payload).unwrap();
            let read = ServerMsg::read(&mut stream.as_slice());
            assert_eq!(kind(read), ErrorKind::InvalidData, "{payload:?}");
        }
    }

    #[test]
    fn wrong_lengths_are_refused() {
        // One byte for an `Ack` or a `Detached`, which take none.
        let stream = [1, 0, 0, 0, 3, 0];
        assert_eq!(
            kind(ClientMsg::read(&mut &stream[..])),
            ErrorKind::InvalidData
        );
        let stream = [1, 0, 0, 0, 2, 0];
        assert_eq!(
            kind(ServerMsg::read(&mut &stream[..])),
            ErrorKind::InvalidData
        );
        // Refused from the header, before anything is allocated or read.
        let stream = [255, 255, 255, 255, 1];
        assert_eq!(
            kind(ClientMsg::read(&mut &stream[..])),
            ErrorKind::InvalidData
        );
        let frame = ServerMsg::Frame(vec![0; MAX_PAYLOAD + 1]);
        assert_eq!(kind(frame.write(&mut Vec::new())), ErrorKind::InvalidData);
    }
}
