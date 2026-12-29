//! Just enough of Discord's local IPC protocol to set an activity.
//!
//! Discord listens on a unix socket and speaks a very small framed protocol:
//! a little-endian opcode, a little-endian length, then a JSON body. This
//! module builds those frames and keeps the connection alive.

use std::env;
use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;

/// Where Discord keeps its sockets, in the order it is worth trying.
pub fn socket_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    if let Some(directory) = env::var_os("DISCORD_IPC_DIR") {
        let directory = PathBuf::from(directory);
        for index in 0..10 {
            paths.push(directory.join(format!("discord-ipc-{index}")));
        }
        return paths;
    }
    let mut roots: Vec<PathBuf> = Vec::new();
    for variable in ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"] {
        if let Some(value) = env::var_os(variable) {
            roots.push(PathBuf::from(value));
        }
    }
    roots.push(PathBuf::from("/tmp"));
    for root in roots {
        for index in 0..10 {
            let candidate = root.join(format!("discord-ipc-{index}"));
            if !paths.contains(&candidate) {
                paths.push(candidate);
            }
        }
    }
    paths
}

pub struct Connection {
    stream: UnixStream,
}

impl Connection {
    /// Connect to the first socket that answers and complete the handshake.
    pub fn open(client_id: &str) -> Result<Self, String> {
        let mut last_error = String::from("Discord is not running (no discord-ipc socket found)");
        for path in socket_paths() {
            if !path.exists() {
                continue;
            }
            match UnixStream::connect(&path) {
                Ok(mut stream) => {
                    let handshake = format!("{{\"v\":1,\"client_id\":\"{}\"}}", escape(client_id));
                    if let Err(error) = write_frame(&mut stream, OP_HANDSHAKE, &handshake) {
                        last_error = error;
                        continue;
                    }
                    return Ok(Connection { stream });
                }
                Err(error) => last_error = format!("cannot connect to {}: {error}", path.display()),
            }
        }
        Err(last_error)
    }

    /// Tell Discord what the user is doing right now.
    pub fn set_activity(&mut self, pid: u32, details: &str, state: &str) -> Result<(), String> {
        let started = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_millis())
            .unwrap_or(0);
        let mut payload = String::new();
        payload.push_str("{\"cmd\":\"SET_ACTIVITY\",\"args\":{\"pid\":");
        payload.push_str(&pid.to_string());
        payload.push_str(",\"activity\":{\"details\":\"");
        payload.push_str(&escape(details));
        payload.push_str("\",\"state\":\"");
        payload.push_str(&escape(state));
        payload.push_str("\",\"assets\":{\"large_image\":\"itch\",\"large_text\":\"itch.io\"},\"timestamps\":{\"start\":");
        payload.push_str(&started.to_string());
        payload.push_str("}}},\"nonce\":\"");
        payload.push_str(&nonce());
        payload.push_str("\"}");
        write_frame(&mut self.stream, OP_FRAME, &payload)
    }

    /// Take the activity down again.
    pub fn clear_activity(&mut self, pid: u32) -> Result<(), String> {
        let payload = format!(
            "{{\"cmd\":\"SET_ACTIVITY\",\"args\":{{\"pid\":{pid},\"activity\":null}},\"nonce\":\"{}\"}}",
            nonce()
        );
        write_frame(&mut self.stream, OP_FRAME, &payload)
    }

    /// Read whatever Discord sent back, without blocking forever.
    #[allow(dead_code)]
    pub fn poll(&mut self) -> Option<String> {
        let mut header = [0u8; 8];
        self.stream.set_nonblocking(true).ok()?;
        let read = self.stream.read(&mut header).ok()?;
        if read < 8 {
            return None;
        }
        let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
        let mut body = vec![0u8; length];
        self.stream.read_exact(&mut body).ok()?;
        self.stream.set_nonblocking(false).ok()?;
        String::from_utf8(body).ok()
    }
}

fn write_frame(stream: &mut UnixStream, opcode: u32, payload: &str) -> Result<(), String> {
    let mut buffer = Vec::with_capacity(8 + payload.len());
    buffer.extend_from_slice(&opcode.to_le_bytes());
    buffer.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    buffer.extend_from_slice(payload.as_bytes());
    stream
        .write_all(&buffer)
        .map_err(|error| format!("cannot talk to Discord: {error}"))
}

/// JSON string escaping for the few characters that can appear in a game name.
pub fn escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            character if (character as u32) < 0x20 => out.push_str(" "),
            character => out.push(character),
        }
    }
    out
}

fn nonce() -> String {
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    format!("itch-presence-{now}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;
    use std::os::unix::net::UnixListener;

    #[test]
    fn names_are_escaped_for_json() {
        assert_eq!(escape("Doki \"Doki\" \\ Club"), "Doki \\\"Doki\\\" \\\\ Club");
        assert_eq!(escape("a\nb"), "a\\nb");
    }

    #[test]
    fn a_frame_carries_its_opcode_and_length() {
        let payload = "{\"v\":1}";
        let mut buffer = Vec::new();
        buffer.extend_from_slice(&OP_HANDSHAKE.to_le_bytes());
        buffer.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        buffer.extend_from_slice(payload.as_bytes());
        assert_eq!(&buffer[..4], &[0, 0, 0, 0]);
        assert_eq!(&buffer[4..8], &[7, 0, 0, 0]);
        assert_eq!(&buffer[8..], payload.as_bytes());
    }

    #[test]
    fn a_connection_sends_a_handshake_then_an_activity() {
        let directory = env::temp_dir().join(format!("itch-presence-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).unwrap();
        let socket = directory.join("discord-ipc-0");
        let listener = UnixListener::bind(&socket).unwrap();

        let reader = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut frames = Vec::new();
            for _ in 0..2 {
                let mut header = [0u8; 8];
                stream.read_exact(&mut header).unwrap();
                let opcode = u32::from_le_bytes([header[0], header[1], header[2], header[3]]);
                let length = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
                let mut body = vec![0u8; length];
                stream.read_exact(&mut body).unwrap();
                frames.push((opcode, String::from_utf8(body).unwrap()));
            }
            frames
        });

        std::env::set_var("DISCORD_IPC_DIR", &directory);
        let mut connection = Connection::open("123456789").unwrap();
        connection.set_activity(4242, "The Freak Circus", "Playing").unwrap();
        let frames = reader.join().unwrap();

        assert_eq!(frames[0].0, OP_HANDSHAKE);
        assert!(frames[0].1.contains("\"v\":1"));
        assert!(frames[0].1.contains("123456789"));
        assert_eq!(frames[1].0, OP_FRAME);
        assert!(frames[1].1.contains("SET_ACTIVITY"));
        assert!(frames[1].1.contains("The Freak Circus"));
        assert!(frames[1].1.contains("\"pid\":4242"));

        std::env::remove_var("DISCORD_IPC_DIR");
        let _ = std::fs::remove_dir_all(&directory);
    }
}
