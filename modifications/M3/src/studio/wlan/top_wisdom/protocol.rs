//! The wire protocol of Top Wisdom / RICOMA printers, as used by
//! EMB Link: raw TCP on port 222, with a 50-byte big-endian header and
//! at most 1024 bytes of payload after it.
//!
//! Commands (header bytes 0..=1):
//!   2  keep-alive, the printer answers with 3
//!   3  status, sent in answer to command 2 (not on its own when the socket opens)
//!   4  upload chunk acknowledgement, sent in answer to command 0
//!   5  directory listing finished
//!   8  ask for a page of the directory listing
//!   9  a page of the directory listing (20-byte entries after the header)
//!   11 download one file (its ID in header bytes 13..=14)
//!   12 start a session, sent once before the first listing
//!   0  file data, in chunks of at most 1024 bytes, in either direction
//!
//! Header layout (multi-byte fields are big-endian):
//!   0..=1   command
//!   4..=7   whole file size for data packets, else zero
//!   8..=11  packet counter (chunks start at 1; a download request has its
//!           own counter; commands use 0)
//!   12      final-chunk flag for data packets; 1 on commands 2, 5, 8, 12
//!   13..=26 file name (up to 8 base bytes at 13..=20 and 3 extension bytes
//!           at 21..=23, or up to 14 bytes without a 3-letter extension)
//!   27..=28 directory total in command 9
//!   29..=30 payload length
//!   31..=32 auto-incrementing sequence number
//!   33..=49 zero (room for a longer name, unused by EMB Link)
//!
//! Each upload chunk (command 0) goes on a new TCP connection, and the printer
//! answers it with command 4 on that connection. Each download chunk is asked
//! for on a new TCP connection too, with command 11, its chunk number in
//! bytes 8..=11, and the file ID in bytes 13..=14; the printer answers with
//! command 0 carrying that chunk. The listing is read again after an upload.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream, ToSocketAddrs, UdpSocket};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

/// The port EMB Link and Topwisdom printers use.
pub(crate) const PORT: u16 = 222;
/// The most payload one packet carries.
pub(crate) const MAX_PAYLOAD: usize = 1024;
/// Bytes before the payload.
pub(crate) const HEADER_LEN: usize = 50;
/// A listing page is normally at most 1024 bytes; allow some slack.
const MAX_FRAME_PAYLOAD: usize = 64 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(6);
const IO_TIMEOUT: Duration = Duration::from_secs(10);
/// The printer sometimes ignores the first keep-alive; wait briefly and ask again.
#[cfg(not(test))]
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(4);
#[cfg(test)]
const HANDSHAKE_TIMEOUT: Duration = Duration::from_millis(150);
const HANDSHAKE_ATTEMPTS: usize = 3;
/// A dropped handshake is retried on a fresh connection.
const FETCH_ATTEMPTS: usize = 2;
const FETCH_RETRY: Duration = Duration::from_millis(250);
/// The printer ignores session commands sent too soon after its status frame;
/// wait briefly before starting a session.
const SESSION_PAUSE: Duration = Duration::from_millis(700);
/// The printer also ignores the first directory request when it follows the
/// session command too closely.
const LIST_PAUSE: Duration = Duration::from_millis(300);
/// Wi-Fi printers can take several seconds to accept TCP; probe every host at once.
const SCAN_CONNECT: Duration = Duration::from_secs(5);
const SCAN_READ: Duration = Duration::from_millis(2500);
const PROBE_ATTEMPTS: usize = 3;
/// A download chunk can lose its connection; asking again is safe.
const DOWNLOAD_ATTEMPTS: usize = 4;
const DOWNLOAD_RETRY: Duration = Duration::from_millis(300);
/// EMB Link sleeps between upload chunks so the printer can keep up.
#[cfg(not(test))]
const UPLOAD_PACE: Duration = Duration::from_millis(10);
#[cfg(test)]
const UPLOAD_PACE: Duration = Duration::ZERO;

fn be16(bytes: &[u8], at: usize) -> u16 {
    u16::from_be_bytes([bytes[at], bytes[at + 1]])
}

fn be32(bytes: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

fn put16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_be_bytes());
}

fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_be_bytes());
}

/// The status the printer sends at the start of a session.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct PrinterStatus {
    /// Files the printer reports; the listing can differ for a moment.
    pub file_count: u16,
    /// 0, 1 and 8 mean ready (the tested printer reports 0). Other values are
    /// the printer's own state.
    pub code: u8,
    /// The informational values shown in EMB Link's machine list.
    pub info1: u32,
    pub info2: u32,
}

impl PrinterStatus {
    pub(crate) fn ready(&self) -> bool {
        self.code == 0 || self.code == 1 || self.code == 8
    }

    fn from_frame(frame: &Frame) -> Self {
        Self {
            file_count: frame.id,
            code: frame.status_byte,
            info1: frame.info1,
            info2: frame.info2,
        }
    }
}

/// One file in the printer's directory.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RemoteFile {
    pub name: String,
    /// The ID the printer's listing carries, ready for a download request.
    pub id: u16,
    pub size: u32,
}

/// A printer found by a network search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Discovered {
    pub host: String,
    pub status: PrinterStatus,
}

#[derive(Debug)]
#[allow(dead_code)]
struct Frame {
    opcode: u16,
    counter: u32,
    total_size: u32,
    flag: u8,
    total_count: u16,
    status_byte: u8,
    info1: u32,
    info2: u32,
    id: u16,
    name: [u8; 14],
    payload: Vec<u8>,
}

impl Frame {
    fn read_from(stream: &mut TcpStream) -> io::Result<Self> {
        let mut header = [0u8; HEADER_LEN];
        stream.read_exact(&mut header)?;
        let payload_len = be16(&header, 29) as usize;
        if payload_len > MAX_FRAME_PAYLOAD {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("frame payload too large ({payload_len} bytes)"),
            ));
        }
        let mut payload = vec![0u8; payload_len];
        if payload_len > 0 {
            stream.read_exact(&mut payload)?;
        }
        let mut name = [0u8; 14];
        name.copy_from_slice(&header[13..27]);
        Ok(Self {
            opcode: be16(&header, 0),
            total_size: be32(&header, 4),
            counter: be32(&header, 8),
            flag: header[12],
            id: be16(&header, 13),
            total_count: be16(&header, 27),
            status_byte: header[16],
            info1: be32(&header, 19),
            info2: be32(&header, 23),
            name,
            payload,
        })
    }
}

/// How a file name is cut down for the printer's 14-byte name field:
/// names with a 3-letter extension keep up to 8 base characters plus the
/// extension; anything else keeps up to 14 characters. This is EMB Link's
/// own rule, so conflict checks compare what the printer will see.
pub(crate) fn canonical_name(name: &str) -> String {
    let bytes = name.as_bytes();
    if bytes.len() > 4 && bytes[bytes.len() - 4] == b'.' {
        let dot = bytes.len() - 4;
        let base = &bytes[..dot.min(8)];
        let extension = &bytes[dot + 1..];
        format!(
            "{}.{}",
            String::from_utf8_lossy(base),
            String::from_utf8_lossy(extension)
        )
    } else {
        let kept = &bytes[..bytes.len().min(14)];
        String::from_utf8_lossy(kept).into_owned()
    }
}

fn wire_name(name: &str) -> [u8; 14] {
    let bytes = name.as_bytes();
    let mut out = [0u8; 14];
    if bytes.len() > 4 && bytes[bytes.len() - 4] == b'.' {
        let dot = bytes.len() - 4;
        let base = dot.min(8);
        out[..base].copy_from_slice(&bytes[..base]);
        out[8..11].copy_from_slice(&bytes[dot + 1..]);
    } else {
        let kept = bytes.len().min(14);
        out[..kept].copy_from_slice(&bytes[..kept]);
    }
    out
}

/// Why a local or renamed file name cannot be sent as it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum NameIssue {
    Empty,
    Characters,
    TooLong,
}

/// Check a name before uploading it. Unlike [`canonical_name`], this
/// refuses names the printer would silently shorten.
pub(crate) fn validate_upload_name(name: &str) -> Result<(), NameIssue> {
    if name.trim().is_empty() {
        return Err(NameIssue::Empty);
    }
    if name.trim() != name
        || name
            .bytes()
            .any(|b| !(0x20..=0x7e).contains(&b) || b == b'/' || b == b'\\')
    {
        return Err(NameIssue::Characters);
    }
    if canonical_name(name) != name {
        return Err(NameIssue::TooLong);
    }
    Ok(())
}

fn compare_key(name: &str) -> String {
    canonical_name(name.trim().trim_end_matches('\0')).to_ascii_lowercase()
}

/// Whether `name` collides with a file already on the printer. The
/// printer's file system is treated as case-insensitive.
pub(crate) fn is_taken(name: &str, taken: &[String]) -> bool {
    let key = compare_key(name);
    taken.iter().any(|other| compare_key(other) == key)
}

/// A free name close to `name` for the rename prompt.
pub(crate) fn suggest_name(name: &str, taken: &[String]) -> String {
    let canonical = canonical_name(name.trim());
    if validate_upload_name(&canonical).is_err() {
        for number in 2..=9999 {
            let stem = format!("FILE{number}");
            let candidate = format!("{}.DST", &stem[..stem.len().min(8)]);
            if validate_upload_name(&candidate).is_ok() && !is_taken(&candidate, taken) {
                return candidate;
            }
        }
        return "FILE.DST".to_string();
    }
    let bytes = canonical.as_bytes();
    let has_ext = bytes.len() > 4 && bytes[bytes.len() - 4] == b'.';
    let (base, extension) = if has_ext {
        (&canonical[..bytes.len() - 4], Some(&canonical[bytes.len() - 3..]))
    } else {
        (canonical.as_str(), None)
    };
    let cap: usize = if extension.is_some() { 8 } else { 14 };
    for number in 2..=9999 {
        let suffix = format!("-{number}");
        let keep = cap.saturating_sub(suffix.len()).max(1).min(base.len());
        let stem = &base[..keep];
        let candidate = match extension {
            Some(ext) => format!("{stem}{suffix}.{ext}"),
            None => format!("{stem}{suffix}"),
        };
        if validate_upload_name(&candidate).is_ok() && !is_taken(&candidate, taken) {
            return candidate;
        }
    }
    "FILE.DST".to_string()
}

/// Build a frame as EMB Link does. The sequence number is placed in the
/// header and incremented for the next frame by the caller.
fn build_frame(
    opcode: u16,
    counter: u32,
    flag: u8,
    total_size: u32,
    name: Option<&str>,
    payload: &[u8],
    sequence: u16,
) -> Vec<u8> {
    debug_assert!(payload.len() <= MAX_PAYLOAD);
    let mut out = vec![0u8; HEADER_LEN + payload.len()];
    put16(&mut out, 0, opcode);
    put32(&mut out, 4, total_size);
    put32(&mut out, 8, counter);
    out[12] = flag;
    if let Some(name) = name {
        out[13..27].copy_from_slice(&wire_name(name));
    }
    put16(&mut out, 29, payload.len() as u16);
    put16(&mut out, 31, sequence);
    out[HEADER_LEN..].copy_from_slice(payload);
    out
}

fn command_frame(opcode: u16, counter: u32, flag: u8, sequence: u16) -> Vec<u8> {
    build_frame(opcode, counter, flag, 0, None, &[], sequence)
}

/// Trim an address typed by hand: spaces, a pasted URL, a path, or a
/// `:222` suffix are accepted.
pub(crate) fn clean_host(input: &str) -> String {
    let mut host = input.trim();
    for prefix in ["http://", "https://"] {
        if let Some(rest) = host.strip_prefix(prefix) {
            host = rest;
        }
    }
    if let Some((before, _)) = host.split_once('/') {
        host = before;
    }
    if let Some((before, after)) = host.rsplit_once(':')
        && !before.contains(':')
        && !after.is_empty()
        && after.bytes().all(|b| b.is_ascii_digit())
    {
        host = before;
    }
    host.trim().to_string()
}

fn comm_error(error: io::Error) -> String {
    match error.kind() {
        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock => {
            "the printer did not answer in time".to_string()
        }
        io::ErrorKind::UnexpectedEof => "the printer closed the connection".to_string(),
        io::ErrorKind::ConnectionRefused => "the connection was refused".to_string(),
        _ => error.to_string(),
    }
}

fn resolve(host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
    let host = clean_host(host);
    if host.is_empty() {
        return Err("enter the printer's IP address".to_string());
    }
    let target = if host.parse::<Ipv4Addr>().is_ok() {
        format!("{host}:{port}")
    } else if host.parse::<Ipv6Addr>().is_ok() {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    target
        .to_socket_addrs()
        .map(|addresses| addresses.collect())
        .map_err(|e| format!("could not look up {host}: {e}"))
}

fn open_stream(host: &str, port: u16) -> Result<TcpStream, String> {
    let addresses = resolve(host, port)?;
    let mut last = None;
    for address in addresses {
        match TcpStream::connect_timeout(&address, CONNECT_TIMEOUT) {
            Ok(stream) => {
                let _ = stream.set_nodelay(true);
                let _ = stream.set_read_timeout(Some(IO_TIMEOUT));
                let _ = stream.set_write_timeout(Some(IO_TIMEOUT));
                return Ok(stream);
            }
            Err(e) => last = Some(e),
        }
    }
    Err(match last {
        Some(e) => format!(
            "could not connect to {}:{}: {}",
            clean_host(host),
            port,
            comm_error(e)
        ),
        None => format!("could not connect to {}:{}", clean_host(host), port),
    })
}

/// A connected printer session.
struct Client {
    stream: TcpStream,
    sequence: u16,
    initialized: bool,
}

/// Read frames until the printer's status (command 3) arrives. The
/// printer can send other frames first, so both the search probe and a
/// normal handshake skip them the same way.
fn read_status_frame(stream: &mut TcpStream, attempts: usize) -> io::Result<Option<Frame>> {
    for _ in 0..attempts {
        let frame = Frame::read_from(stream)?;
        if frame.opcode == 3 {
            return Ok(Some(frame));
        }
    }
    Ok(None)
}

impl Client {
    fn connect(host: &str, port: u16) -> Result<Self, String> {
        let stream = open_stream(host, port)?;
        Ok(Self {
            stream,
            sequence: 0,
            initialized: false,
        })
    }

    fn handshake(&mut self) -> Result<PrinterStatus, String> {
        let _ = self.stream.set_read_timeout(Some(HANDSHAKE_TIMEOUT));
        let mut last = "the printer did not send its status after the keep-alive".to_string();
        for _ in 0..HANDSHAKE_ATTEMPTS {
            self.send_simple(2, 1)?;
            match read_status_frame(&mut self.stream, 8) {
                Ok(Some(frame)) => {
                    let _ = self.stream.set_read_timeout(Some(IO_TIMEOUT));
                    return Ok(PrinterStatus::from_frame(&frame));
                }
                Ok(None) => {}
                Err(error)
                    if matches!(
                        error.kind(),
                        io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                    ) =>
                {
                    last = format!("no answer to the handshake: {}", comm_error(error));
                }
                Err(error) => {
                    return Err(format!("no answer to the handshake: {}", comm_error(error)));
                }
            }
        }
        Err(last)
    }

    fn send_frame(&mut self, frame: Vec<u8>) -> Result<(), String> {
        self.stream
            .write_all(&frame)
            .and_then(|()| self.stream.flush())
            .map_err(|e| format!("could not send to the printer: {}", comm_error(e)))
    }

    fn send_simple(&mut self, opcode: u16, flag: u8) -> Result<(), String> {
        let frame = command_frame(opcode, 0, flag, self.sequence);
        self.sequence = self.sequence.wrapping_add(1);
        self.send_frame(frame)
    }

    fn read_for(&mut self, opcode: u16) -> Result<Frame, String> {
        for _ in 0..32 {
            let frame = Frame::read_from(&mut self.stream)
                .map_err(|e| format!("lost the printer: {}", comm_error(e)))?;
            if frame.opcode == opcode {
                return Ok(frame);
            }
            if frame.opcode == 3 {
                continue;
            }
            return Err(format!(
                "unexpected reply from the printer (command {})",
                frame.opcode
            ));
        }
        Err(format!("the printer kept sending other replies instead of command {opcode}"))
    }

    fn session_ready(&mut self) -> Result<(), String> {
        if !self.initialized {
            self.send_simple(12, 1)?;
            self.initialized = true;
        }
        Ok(())
    }

    /// Read the printer's directory, asking for another page until the
    /// total count from command 9 is reached.
    fn list_files(&mut self, start_session: bool) -> Result<Vec<RemoteFile>, String> {
        if start_session {
            self.session_ready()?;
            if !LIST_PAUSE.is_zero() {
                std::thread::sleep(LIST_PAUSE);
            }
        }
        let mut files = Vec::new();
        let mut pages = 0usize;
        loop {
            if pages >= 512 {
                return Err("the printer sent too many directory pages".to_string());
            }
            self.send_simple(8, 1)?;
            let frame = self.read_for(9)?;
            pages += 1;
            let total = frame.total_count as usize;
            let entries = frame.payload.chunks_exact(20).count();
            for entry in frame.payload.chunks_exact(20) {
                let mut end = 12;
                while end > 0 && matches!(entry[end - 1], 0 | b' ') {
                    end -= 1;
                }
                let name = String::from_utf8_lossy(&entry[..end]).into_owned();
                let id = be16(entry, 12).saturating_add(1);
                let size = be32(entry, 14);
                let name = if name.is_empty() {
                    format!("FILE{id}")
                } else {
                    name
                };
                files.push(RemoteFile { name, id, size });
            }
            if files.len() >= total {
                break;
            }
            if entries == 0 {
                return Err(
                    "the printer sent an empty directory page before the list was complete"
                        .to_string(),
                );
            }
        }
        self.send_simple(5, 1)?;
        Ok(files)
    }

}

/// Ask for one download chunk on its own connection. The printer closes or
/// drops these connections now and then, so a failed request is tried again.
fn request_download_chunk(
    host: &str,
    port: u16,
    id: u16,
    counter: u32,
) -> Result<Frame, String> {
    let mut last = "the printer did not send the file chunk".to_string();
    for attempt in 0..DOWNLOAD_ATTEMPTS {
        let result = (|| -> Result<Frame, String> {
            let mut stream = open_stream(host, port)?;
            let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
            let mut frame = command_frame(11, counter, 0, 0);
            put16(&mut frame, 13, id);
            stream
                .write_all(&frame)
                .and_then(|()| stream.flush())
                .map_err(|e| format!("could not send to the printer: {}", comm_error(e)))?;
            let reply = Frame::read_from(&mut stream)
                .map_err(|e| format!("no answer from the printer: {}", comm_error(e)))?;
            if reply.opcode != 0 {
                return Err(format!(
                    "unexpected reply from the printer (command {})",
                    reply.opcode
                ));
            }
            Ok(reply)
        })();
        match result {
            Ok(frame) => return Ok(frame),
            Err(error) => last = error,
        }
        if attempt + 1 < DOWNLOAD_ATTEMPTS && !DOWNLOAD_RETRY.is_zero() {
            std::thread::sleep(DOWNLOAD_RETRY);
        }
    }
    Err(last)
}

/// Wait for command 4 from the printer and make sure it names this chunk.
fn wait_for_upload_ack(stream: &mut TcpStream, counter: u32, flag: u8) -> Result<(), String> {
    for _ in 0..8 {
        let reply = Frame::read_from(stream).map_err(|e| {
            format!(
                "no acknowledgement from the printer for the upload: {}",
                comm_error(e)
            )
        })?;
        if reply.opcode == 3 {
            continue;
        }
        if reply.opcode != 4 {
            return Err(format!(
                "unexpected reply from the printer (command {})",
                reply.opcode
            ));
        }
        if reply.counter != counter || (reply.flag & 1) != (flag & 1) {
            return Err("the printer acknowledged the wrong upload chunk".to_string());
        }
        return Ok(());
    }
    Err("the printer kept sending other replies instead of an upload acknowledgement".to_string())
}

/// Send one upload chunk on its own connection, as EMB Link does, and wait
/// for the printer to acknowledge it.
fn send_upload_chunk(
    host: &str,
    port: u16,
    frame: Vec<u8>,
    counter: u32,
    flag: u8,
) -> Result<(), String> {
    let mut stream = open_stream(host, port)?;
    stream
        .write_all(&frame)
        .and_then(|()| stream.flush())
        .map_err(|e| format!("could not send to the printer: {}", comm_error(e)))?;
    wait_for_upload_ack(&mut stream, counter, flag)
}

fn upload_data(
    host: &str,
    port: u16,
    name: &str,
    data: &[u8],
    progress: &mut impl FnMut(u64, u64),
) -> Result<(), String> {
    let total = u32::try_from(data.len())
        .map_err(|_| "the file is too large for the printer (over 4 GB)".to_string())?;
    let mut sequence = 0u16;
    if data.is_empty() {
        let frame = build_frame(0, 1, 1, total, Some(name), &[], sequence);
        send_upload_chunk(host, port, frame, 1, 1)?;
        progress(0, 0);
        return Ok(());
    }
    let chunks = data.chunks(MAX_PAYLOAD).count();
    let mut sent = 0u64;
    for (index, chunk) in data.chunks(MAX_PAYLOAD).enumerate() {
        let last = index + 1 == chunks;
        let counter = (index + 1) as u32;
        let flag = u8::from(last);
        let frame = build_frame(0, counter, flag, total, Some(name), chunk, sequence);
        sequence = sequence.wrapping_add(1);
        send_upload_chunk(host, port, frame, counter, flag)?;
        sent += chunk.len() as u64;
        progress(sent, u64::from(total));
        if !last && !UPLOAD_PACE.is_zero() {
            std::thread::sleep(UPLOAD_PACE);
        }
    }
    Ok(())
}

/// Ask a printer for its status, closing the connection after the
/// handshake. Test helper for the probe path.
#[cfg(test)]
pub(crate) fn probe(host: &str, port: u16) -> Result<PrinterStatus, String> {
    let mut client = Client::connect(host, port)?;
    client.handshake()
}

fn can_retry_session(error: &str) -> bool {
    !error.starts_with("could not connect")
        && !error.starts_with("could not look up")
        && !error.starts_with("enter the printer")
}

/// Open a session, read its status and its whole directory. A printer that
/// drops or ignores the handshake is tried again on a fresh connection.
pub(crate) fn fetch_files(
    host: &str,
    port: u16,
) -> Result<(PrinterStatus, Vec<RemoteFile>), String> {
    let mut last = String::new();
    for attempt in 0..FETCH_ATTEMPTS {
        let result = (|| -> Result<(PrinterStatus, Vec<RemoteFile>), String> {
            let mut client = Client::connect(host, port)?;
            let status = client.handshake()?;
            if !SESSION_PAUSE.is_zero() {
                std::thread::sleep(SESSION_PAUSE);
            }
            let files = client.list_files(true)?;
            Ok((status, files))
        })();
        match result {
            Ok(found) => return Ok(found),
            Err(error) => last = error,
        }
        if attempt + 1 < FETCH_ATTEMPTS && can_retry_session(&last) {
            std::thread::sleep(FETCH_RETRY);
        } else {
            break;
        }
    }
    Err(last)
}

/// Download one file from the printer to `destination`. The bytes are
/// written to a temporary file first, so a failed transfer never leaves a
/// truncated file under the chosen name.
pub(crate) fn download_file(
    host: &str,
    port: u16,
    id: u16,
    destination: &Path,
    mut progress: impl FnMut(u64, u64),
) -> Result<(), String> {
    let (_status, files) = fetch_files(host, port)?;
    let file = files
        .iter()
        .find(|file| file.id == id)
        .ok_or_else(|| "that file is no longer on the printer; refresh the list".to_string())?;
    let total = u64::from(file.size);
    let part = part_path(destination);
    let mut out = File::create(&part)
        .map_err(|e| format!("could not create {}: {e}", part.display()))?;
    let result = (|| -> Result<(), String> {
        let mut received = 0u64;
        let mut counter = 1u32;
        loop {
            let frame = request_download_chunk(host, port, id, counter)?;
            if !frame.payload.is_empty() {
                out.write_all(&frame.payload)
                    .map_err(|e| format!("could not write {}: {e}", part.display()))?;
                received += frame.payload.len() as u64;
                progress(received, total);
            }
            if frame.flag & 1 != 0 {
                break;
            }
            if frame.payload.is_empty() {
                return Err(
                    "the printer sent an empty download chunk before the file was complete"
                        .to_string(),
                );
            }
            counter = counter.wrapping_add(1);
            if counter == 1 {
                return Err("the printer sent too many download chunks".to_string());
            }
        }
        out.flush()
            .map_err(|e| format!("could not finish {}: {e}", part.display()))?;
        if received != total {
            return Err(format!(
                "the printer sent {received} bytes of a {total}-byte file"
            ));
        }
        Ok(())
    })();
    drop(out);
    if let Err(error) = result {
        let _ = fs::remove_file(&part);
        return Err(error);
    }
    replace_download(&part, destination)
}

fn part_path(destination: &Path) -> PathBuf {
    let mut name = destination
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| "download".into());
    name.push(".top-wisdom-part");
    destination.with_file_name(name)
}

fn old_path(destination: &Path) -> PathBuf {
    let mut name = destination
        .file_name()
        .map(|n| n.to_os_string())
        .unwrap_or_else(|| "download".into());
    name.push(".top-wisdom-old");
    destination.with_file_name(name)
}

/// Put the finished temporary file in place of `destination`. An existing
/// file is kept aside until the new one is in place, so a failed rename
/// leaves the old file where it was (Windows will not rename over one).
fn replace_download(part: &Path, destination: &Path) -> Result<(), String> {
    if !destination.exists() {
        return fs::rename(part, destination).map_err(|e| {
            let _ = fs::remove_file(part);
            format!("could not save {}: {e}", destination.display())
        });
    }
    let old = old_path(destination);
    let _ = fs::remove_file(&old);
    if let Err(error) = fs::rename(destination, &old) {
        let _ = fs::remove_file(part);
        return Err(format!("could not replace {}: {error}", destination.display()));
    }
    if let Err(error) = fs::rename(part, destination) {
        let _ = fs::rename(&old, destination);
        let _ = fs::remove_file(part);
        return Err(format!("could not save {}: {error}", destination.display()));
    }
    let _ = fs::remove_file(&old);
    Ok(())
}

/// Why an upload stopped. A name that turned out to be taken (the
/// printer's listing is read again just before sending) comes back with
/// the fresh listing, so the window can ask for another name at once.
#[derive(Debug)]
pub(crate) enum UploadError {
    Conflict {
        target: String,
        status: PrinterStatus,
        files: Vec<RemoteFile>,
    },
    Other(String),
}

impl std::fmt::Display for UploadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UploadError::Conflict { target, .. } => write!(
                f,
                "a file named \"{target}\" is already on the printer; choose another name"
            ),
            UploadError::Other(message) => f.write_str(message),
        }
    }
}

/// Read `local` and upload it as `target_name`. The printer's directory is
/// read first, so a name that appeared in the meantime is refused instead
/// of overwritten unless `overwrite` is true; it is read again afterwards
/// for the updated list.
pub(crate) fn upload_file(
    host: &str,
    port: u16,
    local: &Path,
    target_name: &str,
    overwrite: bool,
    mut progress: impl FnMut(u64, u64),
) -> Result<(PrinterStatus, Vec<RemoteFile>), UploadError> {
    let target = canonical_name(target_name.trim());
    validate_upload_name(&target)
        .map_err(|_| UploadError::Other("the printer cannot use that file name".to_string()))?;
    let data = fs::read(local)
        .map_err(|e| UploadError::Other(format!("could not read {}: {e}", local.display())))?;
    let (status, files) = fetch_files(host, port).map_err(UploadError::Other)?;
    let names: Vec<String> = files.iter().map(|file| file.name.clone()).collect();
    if !overwrite && is_taken(&target, &names) {
        return Err(UploadError::Conflict {
            target,
            status,
            files,
        });
    }
    upload_data(host, port, &target, &data, &mut progress).map_err(UploadError::Other)?;
    let (status, refreshed) = fetch_files(host, port).map_err(UploadError::Other)?;
    Ok((status, refreshed))
}

/// The IPv4 address this computer uses for its default route, if any.
/// The UDP socket only asks the OS to choose the active interface: the
/// standard broadcast address is a route lookup target, not a printer or
/// network address. No subnet or printer address is hard-coded.
fn local_ipv4() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    let _ = socket.set_broadcast(true);
    socket
        .connect(SocketAddr::from((Ipv4Addr::BROADCAST, 9)))
        .ok()?;
    match socket.local_addr().ok()? {
        SocketAddr::V4(address)
            if !address.ip().is_unspecified() && !address.ip().is_loopback() =>
        {
            Some(*address.ip())
        }
        _ => None,
    }
}

/// Every usable host address in the /24 subnet of `local`.
fn subnet_hosts(local: Ipv4Addr) -> Vec<Ipv4Addr> {
    let octets = local.octets();
    (1..=254u8)
        .map(|last| Ipv4Addr::new(octets[0], octets[1], octets[2], last))
        .collect()
}

/// Addresses to try in a search: only the computer's current /24 subnet.
/// Empty when no local IPv4 address can be found, so the window says that
/// no printer was found instead of scanning a hard-coded network.
pub(crate) fn search_hosts() -> Vec<Ipv4Addr> {
    local_ipv4().map(subnet_hosts).unwrap_or_default()
}

fn probe_host(ip: Ipv4Addr, port: u16) -> Option<PrinterStatus> {
    let address = SocketAddr::from((ip, port));
    let mut stream = TcpStream::connect_timeout(&address, SCAN_CONNECT).ok()?;
    let _ = stream.set_nodelay(true);
    let _ = stream.set_read_timeout(Some(SCAN_READ));
    let _ = stream.set_write_timeout(Some(SCAN_READ));
    for sequence in 0..PROBE_ATTEMPTS as u16 {
        if stream
            .write_all(&command_frame(2, 0, 1, sequence))
            .and_then(|()| stream.flush())
            .is_err()
        {
            return None;
        }
        match read_status_frame(&mut stream, 8) {
            Ok(Some(frame)) => return Some(PrinterStatus::from_frame(&frame)),
            Ok(None) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock
                ) => {}
            Err(_) => return None,
        }
    }
    None
}

/// Try every address at once, stopping early if `cancel` is raised.
/// `done` counts the addresses finished so far, for a progress bar.
pub(crate) fn scan_hosts(
    hosts: &[Ipv4Addr],
    port: u16,
    done: &AtomicUsize,
    cancel: &AtomicBool,
) -> Vec<Discovered> {
    use std::sync::Mutex;
    let total = hosts.len();
    if total == 0 {
        return Vec::new();
    }
    let next = AtomicUsize::new(0);
    let found = Mutex::new(Vec::new());
    let workers = total.min(256);
    std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                loop {
                    if cancel.load(Ordering::Relaxed) {
                        break;
                    }
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    if index >= total {
                        break;
                    }
                    if let Some(status) = probe_host(hosts[index], port) {
                        found.lock().unwrap().push(Discovered {
                            host: hosts[index].to_string(),
                            status,
                        });
                    }
                    done.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
    });
    let mut found = found.into_inner().unwrap();
    found.sort_by(|a, b| {
        let key = |host: &str| -> Vec<u8> {
            host.split('.')
                .filter_map(|part| part.parse::<u8>().ok())
                .collect()
        };
        key(&a.host).cmp(&key(&b.host))
    });
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::thread::{self, JoinHandle};
    use std::time::Instant;

    fn status_frame(ready_code: u8, file_count: u16, info1: u32, info2: u32) -> Vec<u8> {
        let mut frame = command_frame(3, 0, 1, 0);
        put16(&mut frame, 13, file_count);
        frame[16] = ready_code;
        put32(&mut frame, 19, info1);
        put32(&mut frame, 23, info2);
        frame
    }

    fn listing_frame(files: &[RemoteFile], total: u16) -> Vec<u8> {
        let mut payload = Vec::with_capacity(files.len() * 20);
        for file in files {
            let mut entry = vec![0u8; 20];
            let name = file.name.as_bytes();
            let kept = name.len().min(12);
            entry[..kept].copy_from_slice(&name[..kept]);
            put16(&mut entry, 12, file.id.saturating_sub(1));
            put32(&mut entry, 14, file.size);
            payload.extend_from_slice(&entry);
        }
        let mut frame = vec![0u8; HEADER_LEN + payload.len()];
        put16(&mut frame, 0, 9);
        put16(&mut frame, 27, total);
        put16(&mut frame, 29, payload.len() as u16);
        put16(&mut frame, 31, 0);
        frame[HEADER_LEN..].copy_from_slice(&payload);
        frame
    }

    fn data_frame(
        counter: u32,
        final_chunk: bool,
        total_size: u32,
        name: &str,
        payload: &[u8],
    ) -> Vec<u8> {
        build_frame(
            0,
            counter,
            u8::from(final_chunk),
            total_size,
            Some(name),
            payload,
            0,
        )
    }

    fn listener() -> TcpListener {
        TcpListener::bind("127.0.0.1:0").unwrap()
    }

    fn read_client_frame(stream: &mut TcpStream) -> Frame {
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        Frame::read_from(stream).unwrap()
    }

    fn write_all(stream: &mut TcpStream, bytes: &[u8]) {
        stream.write_all(bytes).unwrap();
        stream.flush().unwrap();
    }

    fn accept(listener: &TcpListener) -> TcpStream {
        let (stream, _) = listener.accept().unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(5)))
            .unwrap();
        stream
    }

    fn spawn_many<F>(server: F) -> (u16, JoinHandle<()>)
    where
        F: FnOnce(TcpListener) + Send + 'static,
    {
        let listener = listener();
        let port = listener.local_addr().unwrap().port();
        let handle = thread::spawn(move || server(listener));
        (port, handle)
    }

    fn spawn<F>(server: F) -> (u16, JoinHandle<()>)
    where
        F: FnOnce(TcpStream) + Send + 'static,
    {
        spawn_many(move |listener| server(accept(&listener)))
    }

    /// The client asks for status with command 2 before reading command 3.
    fn expect_handshake(stream: &mut TcpStream) {
        let hello = read_client_frame(stream);
        assert_eq!(hello.opcode, 2);
        assert_eq!(hello.counter, 0);
        assert_eq!(hello.flag, 1);
    }

    /// Command 4 on the chunk's own connection.
    fn ack_upload(stream: &mut TcpStream, frame: &Frame) {
        let ack = build_frame(
            4,
            frame.counter,
            frame.flag,
            frame.total_size,
            None,
            &[],
            0,
        );
        write_all(stream, &ack);
    }

    #[test]
    fn frame_layout_and_names_match_emb_link() {
        let frame = build_frame(0, 3, 1, 12, Some("design.dst"), b"abcd", 7);
        assert_eq!(be16(&frame, 0), 0);
        assert_eq!(be32(&frame, 4), 12);
        assert_eq!(be32(&frame, 8), 3);
        assert_eq!(frame[12], 1);
        assert_eq!(&frame[13..21], b"design\0\0".as_slice());
        assert_eq!(&frame[21..24], b"dst".as_slice());
        assert_eq!(be16(&frame, 29), 4);
        assert_eq!(be16(&frame, 31), 7);
        assert_eq!(&frame[HEADER_LEN..], b"abcd");
        assert_eq!(frame.len(), HEADER_LEN + 4);

        assert_eq!(canonical_name("design.dst"), "design.dst");
        assert_eq!(canonical_name("verylongname.dst"), "verylong.dst");
        assert_eq!(canonical_name("noext"), "noext");
        assert_eq!(canonical_name("averyverylongname"), "averyverylongn");
    }

    #[test]
    fn upload_names_are_checked_and_suggestions_are_free() {
        assert_eq!(validate_upload_name("design.dst"), Ok(()));
        assert_eq!(validate_upload_name(""), Err(NameIssue::Empty));
        assert_eq!(validate_upload_name("  design.dst"), Err(NameIssue::Characters));
        assert_eq!(validate_upload_name("a/b.dst"), Err(NameIssue::Characters));
        assert_eq!(validate_upload_name("caf\u{e9}.dst"), Err(NameIssue::Characters));
        assert_eq!(validate_upload_name("toolongname.dst"), Err(NameIssue::TooLong));
        assert_eq!(validate_upload_name("averyverylongname"), Err(NameIssue::TooLong));

        let taken = vec!["OLD.DST".to_string()];
        assert!(is_taken("old.dst", &taken));
        assert!(is_taken("OLD.DST", &taken));
        assert!(!is_taken("new.dst", &taken));

        let taken = vec!["design.dst".to_string(), "design-2.dst".to_string()];
        let suggested = suggest_name("design.dst", &taken);
        assert_eq!(suggested, "design-3.dst");
        assert_eq!(validate_upload_name(&suggested), Ok(()));
        assert!(!is_taken(&suggested, &taken));

        let taken = vec!["filename.dst".to_string()];
        let suggested = suggest_name("filename.dst", &taken);
        assert_eq!(suggested, "filena-2.dst");
        assert_eq!(validate_upload_name(&suggested), Ok(()));
        assert!(!is_taken(&suggested, &taken));

        let bad = suggest_name("caf\u{e9}.dst", &[]);
        assert_eq!(validate_upload_name(&bad), Ok(()));
    }

    #[test]
    fn fetch_files_handles_pages_and_ids() {
        let files = vec![
            RemoteFile { name: "FIRST.DST".into(), id: 1, size: 1200 },
            RemoteFile { name: "SECOND.DST".into(), id: 2, size: 3400 },
            RemoteFile { name: "THIRD.DST".into(), id: 3, size: 0 },
        ];
        let expected = files.clone();
        let (port, server) = spawn(move |mut stream| {
            expect_handshake(&mut stream);
            write_all(&mut stream, &status_frame(1, 3, 0x0102_0304, 0x0506_0708));
            let hello = read_client_frame(&mut stream);
            assert_eq!(hello.opcode, 12);
            assert_eq!(hello.counter, 0);
            assert_eq!(hello.flag, 1);
            let first = read_client_frame(&mut stream);
            assert_eq!(first.opcode, 8);
            write_all(&mut stream, &listing_frame(&files[..2], 3));
            let more = read_client_frame(&mut stream);
            assert_eq!(more.opcode, 8);
            write_all(&mut stream, &listing_frame(&files[2..], 3));
            let done = read_client_frame(&mut stream);
            assert_eq!(done.opcode, 5);
            assert_eq!(done.flag, 1);
        });
        let (status, got) = fetch_files("127.0.0.1", port).unwrap();
        server.join().unwrap();
        assert_eq!(status.code, 1);
        assert!(status.ready());
        assert_eq!(status.file_count, 3);
        assert_eq!(status.info1, 0x0102_0304);
        assert_eq!(status.info2, 0x0506_0708);
        assert_eq!(got, expected);
    }

    #[test]
    fn listing_waits_after_the_status_frame_before_asking() {
        let (port, server) = spawn(|mut stream| {
            expect_handshake(&mut stream);
            write_all(&mut stream, &status_frame(0, 0, 0, 0));
            let sent = Instant::now();
            let first = read_client_frame(&mut stream);
            assert_eq!(first.opcode, 12);
            assert!(
                sent.elapsed() >= SESSION_PAUSE,
                "the session was started too soon after status: {:?}",
                sent.elapsed()
            );
            let started = Instant::now();
            assert_eq!(read_client_frame(&mut stream).opcode, 8);
            assert!(
                started.elapsed() >= LIST_PAUSE,
                "the listing was requested too soon after starting the session: {:?}",
                started.elapsed()
            );
            write_all(&mut stream, &listing_frame(&[], 0));
            assert_eq!(read_client_frame(&mut stream).opcode, 5);
        });
        let (_, files) = fetch_files("127.0.0.1", port).unwrap();
        server.join().unwrap();
        assert!(files.is_empty());
    }

    #[test]
    fn handshake_resends_keep_alive_when_the_first_gets_no_answer() {
        let (port, server) = spawn_many(|listener| {
            let mut stream = accept(&listener);
            let first = read_client_frame(&mut stream);
            assert_eq!(first.opcode, 2);
            assert_eq!(first.flag, 1);
            // Do not answer the first keep-alive; the client must ask again.
            let second = read_client_frame(&mut stream);
            assert_eq!(second.opcode, 2);
            assert_eq!(second.flag, 1);
            write_all(&mut stream, &status_frame(0, 0, 0, 0));
            assert_eq!(read_client_frame(&mut stream).opcode, 12);
            assert_eq!(read_client_frame(&mut stream).opcode, 8);
            write_all(&mut stream, &listing_frame(&[], 0));
            assert_eq!(read_client_frame(&mut stream).opcode, 5);
        });
        let (status, files) = fetch_files("127.0.0.1", port).unwrap();
        server.join().unwrap();
        assert_eq!(status.code, 0);
        assert!(files.is_empty());
    }

    #[test]
    fn fetch_files_retries_after_a_dropped_handshake() {
        let (port, server) = spawn_many(|listener| {
            let mut dropped = accept(&listener);
            let hello = read_client_frame(&mut dropped);
            assert_eq!(hello.opcode, 2);
            drop(dropped);

            let mut stream = accept(&listener);
            expect_handshake(&mut stream);
            write_all(&mut stream, &status_frame(0, 1, 0, 0));
            assert_eq!(read_client_frame(&mut stream).opcode, 12);
            assert_eq!(read_client_frame(&mut stream).opcode, 8);
            let files = vec![RemoteFile { name: "ONE.DST".into(), id: 1, size: 8 }];
            write_all(&mut stream, &listing_frame(&files, 1));
            assert_eq!(read_client_frame(&mut stream).opcode, 5);
        });
        let (status, files) = fetch_files("127.0.0.1", port).unwrap();
        server.join().unwrap();
        assert_eq!(status.file_count, 1);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "ONE.DST");
    }

    #[test]
    fn upload_chunks_data_and_refreshes_the_listing() {
        let mut content = vec![0u8; 2500];
        for (i, byte) in content.iter_mut().enumerate() {
            *byte = (i % 251) as u8;
        }
        let sent_content = content.clone();
        let old = vec![RemoteFile { name: "OLD.DST".into(), id: 1, size: 10 }];
        let (port, server) = spawn_many(move |listener| {
            // First session: status and the old listing.
            let mut stream = accept(&listener);
            expect_handshake(&mut stream);
            write_all(&mut stream, &status_frame(1, 1, 0, 0));
            assert_eq!(read_client_frame(&mut stream).opcode, 12);
            assert_eq!(read_client_frame(&mut stream).opcode, 8);
            write_all(&mut stream, &listing_frame(&old, 1));
            assert_eq!(read_client_frame(&mut stream).opcode, 5);
            drop(stream);

            // One fresh connection for each chunk, each with its command 4
            // acknowledgement before the next chunk may start.
            let mut received = Vec::new();
            for (index, expected_len) in [1024usize, 1024, 452].into_iter().enumerate() {
                let mut stream = accept(&listener);
                let frame = read_client_frame(&mut stream);
                assert_eq!(frame.opcode, 0);
                assert_eq!(frame.counter, index as u32 + 1);
                assert_eq!(frame.total_size, 2500);
                assert_eq!(frame.flag, u8::from(index == 2));
                assert_eq!(frame.payload.len(), expected_len);
                assert_eq!(frame.name, wire_name("NEW.DST"));
                received.extend_from_slice(&frame.payload);
                ack_upload(&mut stream, &frame);
            }
            assert_eq!(received, sent_content);

            // The refreshed listing is read on a new session.
            let mut stream = accept(&listener);
            expect_handshake(&mut stream);
            write_all(&mut stream, &status_frame(1, 2, 0, 0));
            assert_eq!(read_client_frame(&mut stream).opcode, 12);
            assert_eq!(read_client_frame(&mut stream).opcode, 8);
            let refreshed = vec![
                RemoteFile { name: "OLD.DST".into(), id: 1, size: 10 },
                RemoteFile { name: "NEW.DST".into(), id: 2, size: 2500 },
            ];
            write_all(&mut stream, &listing_frame(&refreshed, 2));
            assert_eq!(read_client_frame(&mut stream).opcode, 5);
        });
        let dir = std::env::temp_dir().join(format!("top-wisdom-upload-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let local = dir.join("NEW.DST");
        fs::write(&local, &content).unwrap();
        let mut progress = Vec::new();
        let (status, files) =
            upload_file("127.0.0.1", port, &local, "NEW.DST", false, |sent, total| {
                progress.push((sent, total));
            })
            .unwrap();
        server.join().unwrap();
        assert_eq!(status.code, 1);
        assert_eq!(status.file_count, 2);
        assert_eq!(files.len(), 2);
        assert_eq!(files[1].name, "NEW.DST");
        assert_eq!(progress.last().copied(), Some((2500, 2500)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn upload_refuses_a_name_that_appears_on_the_printer() {
        let existing = vec![RemoteFile { name: "NEW.DST".into(), id: 1, size: 10 }];
        let (port, server) = spawn(move |mut stream| {
            expect_handshake(&mut stream);
            write_all(&mut stream, &status_frame(1, 1, 0, 0));
            assert_eq!(read_client_frame(&mut stream).opcode, 12);
            assert_eq!(read_client_frame(&mut stream).opcode, 8);
            write_all(&mut stream, &listing_frame(&existing, 1));
            assert_eq!(read_client_frame(&mut stream).opcode, 5);
            // Nothing else should arrive: the upload must stop after the
            // conflict check.
            stream
                .set_read_timeout(Some(Duration::from_millis(300)))
                .unwrap();
            assert!(Frame::read_from(&mut stream).is_err());
        });
        let dir = std::env::temp_dir().join(format!("top-wisdom-conflict-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let local = dir.join("new.dst");
        fs::write(&local, b"hello").unwrap();
        let error = upload_file("127.0.0.1", port, &local, "new.dst", false, |_, _| {}).unwrap_err();
        server.join().unwrap();
        match error {
            UploadError::Conflict { target, files, .. } => {
                assert_eq!(target, "new.dst");
                assert_eq!(files.len(), 1);
            }
            other => panic!("expected a conflict, got {other}"),
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn upload_with_override_replaces_a_name_that_is_on_the_printer() {
        let existing = vec![RemoteFile { name: "NEW.DST".into(), id: 1, size: 10 }];
        let (port, server) = spawn_many(move |listener| {
            let mut stream = accept(&listener);
            expect_handshake(&mut stream);
            write_all(&mut stream, &status_frame(1, 1, 0, 0));
            assert_eq!(read_client_frame(&mut stream).opcode, 12);
            assert_eq!(read_client_frame(&mut stream).opcode, 8);
            write_all(&mut stream, &listing_frame(&existing, 1));
            assert_eq!(read_client_frame(&mut stream).opcode, 5);
            drop(stream);

            // The existing name is sent again on a fresh chunk connection.
            let mut stream = accept(&listener);
            let chunk = read_client_frame(&mut stream);
            assert_eq!(chunk.opcode, 0);
            assert_eq!(chunk.counter, 1);
            assert_eq!(chunk.total_size, 4);
            assert_eq!(chunk.flag, 1);
            assert_eq!(chunk.name, wire_name("NEW.DST"));
            assert_eq!(chunk.payload, b"new!");
            ack_upload(&mut stream, &chunk);
            drop(stream);

            // The refreshed listing shows the replaced file.
            let mut stream = accept(&listener);
            expect_handshake(&mut stream);
            write_all(&mut stream, &status_frame(1, 1, 0, 0));
            assert_eq!(read_client_frame(&mut stream).opcode, 12);
            assert_eq!(read_client_frame(&mut stream).opcode, 8);
            let refreshed =
                vec![RemoteFile { name: "NEW.DST".into(), id: 1, size: 4 }];
            write_all(&mut stream, &listing_frame(&refreshed, 1));
            assert_eq!(read_client_frame(&mut stream).opcode, 5);
        });
        let dir = std::env::temp_dir().join(format!("top-wisdom-override-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let local = dir.join("new.dst");
        fs::write(&local, b"new!").unwrap();
        let (status, files) =
            upload_file("127.0.0.1", port, &local, "NEW.DST", true, |_, _| {}).unwrap();
        server.join().unwrap();
        assert_eq!(status.file_count, 1);
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].name, "NEW.DST");
        assert_eq!(files[0].size, 4);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn download_streams_all_chunks_to_the_chosen_file() {
        let content: Vec<u8> = (0..1500).map(|i| (i % 253) as u8).collect();
        let expected = content.clone();
        let (port, server) = spawn_many(move |listener| {
            let mut stream = accept(&listener);
            expect_handshake(&mut stream);
            write_all(&mut stream, &status_frame(8, 1, 0, 0));
            assert_eq!(read_client_frame(&mut stream).opcode, 12);
            assert_eq!(read_client_frame(&mut stream).opcode, 8);
            let listing = vec![RemoteFile { name: "DESIGN.DST".into(), id: 5, size: 1500 }];
            write_all(&mut stream, &listing_frame(&listing, 1));
            assert_eq!(read_client_frame(&mut stream).opcode, 5);
            drop(stream);

            // Each chunk is asked for on a fresh connection, with its own
            // counter and the file ID in bytes 13..=14 (`Frame::id`).
            let (first, second) = content.split_at(1024);
            for (counter, last, chunk) in [(1u32, false, first), (2u32, true, second)] {
                let mut stream = accept(&listener);
                let request = read_client_frame(&mut stream);
                assert_eq!(request.opcode, 11);
                assert_eq!(request.counter, counter);
                assert_eq!(request.flag, 0);
                assert_eq!(request.id, 5);
                write_all(
                    &mut stream,
                    &data_frame(counter, last, 1500, "DESIGN.DST", chunk),
                );
            }
        });
        let dir = std::env::temp_dir().join(format!("top-wisdom-download-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let destination = dir.join("DESIGN.DST");
        let mut progress = Vec::new();
        download_file("127.0.0.1", port, 5, &destination, |bytes, total| {
            progress.push((bytes, total));
        })
        .unwrap();
        server.join().unwrap();
        assert_eq!(fs::read(&destination).unwrap(), expected);
        assert!(!part_path(&destination).exists());
        assert!(!old_path(&destination).exists());
        assert_eq!(progress.last().copied(), Some((1500, 1500)));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn download_replaces_an_existing_file_and_keeps_it_on_failure() {
        // A failed transfer leaves an existing file untouched and no part.
        let (port, server) = spawn_many(move |listener| {
            let mut stream = accept(&listener);
            expect_handshake(&mut stream);
            write_all(&mut stream, &status_frame(1, 1, 0, 0));
            assert_eq!(read_client_frame(&mut stream).opcode, 12);
            assert_eq!(read_client_frame(&mut stream).opcode, 8);
            let listing = vec![RemoteFile { name: "DESIGN.DST".into(), id: 3, size: 1500 }];
            write_all(&mut stream, &listing_frame(&listing, 1));
            assert_eq!(read_client_frame(&mut stream).opcode, 5);
            drop(stream);

            let mut stream = accept(&listener);
            let request = read_client_frame(&mut stream);
            assert_eq!(request.opcode, 11);
            assert_eq!(request.counter, 1);
            assert_eq!(request.id, 3);
            write_all(
                &mut stream,
                &data_frame(1, true, 1500, "DESIGN.DST", &[7u8; 500]),
            );
        });
        let dir = std::env::temp_dir().join(format!("top-wisdom-replace-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let destination = dir.join("DESIGN.DST");
        fs::write(&destination, b"old copy").unwrap();
        let error = download_file("127.0.0.1", port, 3, &destination, |_, _| {}).unwrap_err();
        server.join().unwrap();
        assert!(error.contains("500 bytes"), "{error}");
        assert_eq!(fs::read(&destination).unwrap(), b"old copy");
        assert!(!part_path(&destination).exists());
        assert!(!old_path(&destination).exists());

        // A complete transfer replaces it cleanly.
        let content = vec![9u8; 40];
        let expected = content.clone();
        let (port, server) = spawn_many(move |listener| {
            let mut stream = accept(&listener);
            expect_handshake(&mut stream);
            write_all(&mut stream, &status_frame(1, 1, 0, 0));
            assert_eq!(read_client_frame(&mut stream).opcode, 12);
            assert_eq!(read_client_frame(&mut stream).opcode, 8);
            let listing = vec![RemoteFile { name: "DESIGN.DST".into(), id: 3, size: 40 }];
            write_all(&mut stream, &listing_frame(&listing, 1));
            assert_eq!(read_client_frame(&mut stream).opcode, 5);
            drop(stream);

            let mut stream = accept(&listener);
            let request = read_client_frame(&mut stream);
            assert_eq!(request.opcode, 11);
            assert_eq!(request.counter, 1);
            assert_eq!(request.id, 3);
            write_all(
                &mut stream,
                &data_frame(1, true, 40, "DESIGN.DST", &content),
            );
        });
        download_file("127.0.0.1", port, 3, &destination, |_, _| {}).unwrap();
        server.join().unwrap();
        assert_eq!(fs::read(&destination).unwrap(), expected);
        assert!(!part_path(&destination).exists());
        assert!(!old_path(&destination).exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_finds_only_the_answer_on_port_222() {
        let (port, server) = spawn(move |mut stream| {
            expect_handshake(&mut stream);
            write_all(&mut stream, &status_frame(1, 2, 7, 9));
        });
        let done = AtomicUsize::new(0);
        let cancel = AtomicBool::new(false);
        let found = scan_hosts(&[Ipv4Addr::LOCALHOST], port, &done, &cancel);
        server.join().unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].host, "127.0.0.1");
        assert_eq!(found[0].status.file_count, 2);
        assert_eq!(done.load(Ordering::Relaxed), 1);

        // A port where nothing listens finds nothing, and finishes quickly.
        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let closed_port = closed.local_addr().unwrap().port();
        drop(closed);
        let started = Instant::now();
        let found = scan_hosts(
            &[Ipv4Addr::LOCALHOST],
            closed_port,
            &AtomicUsize::new(0),
            &AtomicBool::new(false),
        );
        assert!(found.is_empty());
        assert!(started.elapsed() < Duration::from_secs(4));
    }

    #[test]
    fn search_skips_frames_before_the_status_answer() {
        let (port, server) = spawn(move |mut stream| {
            expect_handshake(&mut stream);
            write_all(&mut stream, &command_frame(2, 0, 1, 0));
            write_all(&mut stream, &status_frame(1, 5, 0, 0));
        });
        let done = AtomicUsize::new(0);
        let cancel = AtomicBool::new(false);
        let found = scan_hosts(&[Ipv4Addr::LOCALHOST], port, &done, &cancel);
        server.join().unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].status.file_count, 5);
        assert_eq!(done.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn probe_handshake_and_clean_host() {
        let (port, server) = spawn(move |mut stream| {
            expect_handshake(&mut stream);
            write_all(&mut stream, &status_frame(0, 4, 11, 12));
        });
        let status = probe(" 127.0.0.1 ", port).unwrap();
        server.join().unwrap();
        assert_eq!(status.file_count, 4);
        assert_eq!(status.code, 0);
        assert!(status.ready());
        for code in [0, 1, 8] {
            assert!(PrinterStatus { code, ..PrinterStatus::default() }.ready());
        }
        for code in [2, 3, 255] {
            assert!(!PrinterStatus { code, ..PrinterStatus::default() }.ready());
        }

        assert_eq!(clean_host(" printer.local:222 "), "printer.local");
        assert_eq!(clean_host("http://printer.local/"), "printer.local");
    }

    #[test]
    fn search_hosts_use_only_the_current_subnet() {
        let local = Ipv4Addr::new(10, 20, 30, 40);
        let hosts = subnet_hosts(local);
        assert_eq!(hosts.len(), 254);
        assert_eq!(hosts[0], Ipv4Addr::new(10, 20, 30, 1));
        assert_eq!(hosts[253], Ipv4Addr::new(10, 20, 30, 254));
        assert!(hosts.iter().all(|ip| ip.octets()[..3] == [10, 20, 30]));
    }
}
