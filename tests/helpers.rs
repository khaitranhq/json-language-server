use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::mpsc::{self, Receiver},
    time::Duration,
};

pub struct TestHelper {
    process: Child,
    stdin: ChildStdin,
    messages: Receiver<Value>,
    next_id: u64,
}

impl TestHelper {
    #[allow(clippy::new_without_default)] // Test-only helper; callers use new().
    pub fn new() -> Self {
        let mut process = Command::new(env!("CARGO_BIN_EXE_json-language-server"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .expect("Failed to start json-language-server");

        let stdin = process.stdin.take().unwrap();
        let stdout = BufReader::new(process.stdout.take().unwrap());
        let (sender, messages) = mpsc::channel();
        std::thread::spawn(move || {
            let mut stdout = stdout;
            while let Some(message) = read_message(&mut stdout) {
                if sender.send(message).is_err() {
                    break;
                }
            }
        });
        TestHelper {
            process,
            stdin,
            messages,
            next_id: 1,
        }
    }

    // Each integration test compiles this helper separately; some do not initialize the server.
    #[allow(dead_code)]
    pub fn initialize(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": "initialize", "params": {"processId": null, "capabilities": {}}}));
        id
    }

    pub fn initialized(&mut self) {
        self.send(&json!({"jsonrpc": "2.0", "method": "initialized", "params": {}}));
    }

    pub fn shutdown(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.send(&json!({"jsonrpc": "2.0", "id": id, "method": "shutdown", "params": null}));
        id
    }

    pub fn exit(&mut self) {
        self.send(&json!({"jsonrpc": "2.0", "method": "exit", "params": null}));
        self.process.wait().expect("Failed to wait for server exit");
    }

    pub fn send(&mut self, message: &Value) {
        let body = serde_json::to_vec(message).expect("Failed to encode LSP message");
        write!(self.stdin, "Content-Length: {}\r\n\r\n", body.len())
            .expect("Failed to write LSP header");
        self.stdin
            .write_all(&body)
            .expect("Failed to write LSP body");
        self.stdin.flush().expect("Failed to flush LSP message");
    }

    pub fn receive(&mut self) -> Value {
        self.messages
            .recv_timeout(Duration::from_secs(5))
            .expect("Server did not send an LSP message within 5 seconds")
    }

    /// Ignore notifications until the response with the given id arrives.
    pub fn response(&mut self, id: u64) -> Value {
        loop {
            let message = self.receive();
            if message.get("id") == Some(&json!(id)) {
                return message;
            }
        }
    }
}

fn read_message(stdout: &mut BufReader<ChildStdout>) -> Option<Value> {
    let mut length = None;
    loop {
        let mut line = String::new();
        if stdout.read_line(&mut line).ok()? == 0 {
            return None;
        }
        if line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((name, value)) = line.trim_end().split_once(':')
            && name.eq_ignore_ascii_case("Content-Length")
        {
            length = Some(
                value
                    .trim()
                    .parse::<usize>()
                    .expect("Invalid Content-Length"),
            );
        }
    }
    let mut body = vec![0; length.expect("Missing Content-Length")];
    stdout.read_exact(&mut body).ok()?;
    Some(serde_json::from_slice(&body).expect("Invalid JSON in LSP message"))
}

impl Drop for TestHelper {
    fn drop(&mut self) {
        if self.process.try_wait().ok().flatten().is_none() {
            let _ = self.process.kill();
            let _ = self.process.wait();
        }
    }
}
