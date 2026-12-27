//! A LiveKit server of the test's own, for calls of three or more. The real program, which has
//! to be installed (`brew install livekit`).

use crate::{free_port, lan_address};
use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpStream};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Stopped when dropped, or when the test crashes.
pub struct CallServer {
    child: Option<Child>,
    url: String,
    ports: [u16; 3],
}

impl CallServer {
    const KEY: &str = "only-for-tests";
    const SECRET: &str = "only-for-tests-only-for-tests-only-for-tests";

    /// `None`, and why, if there is no LiveKit on this computer. With `VIBE_NEEDS_LIVEKIT` that
    /// is a failure instead.
    #[allow(clippy::print_stderr)] // Whoever runs the tests must see what was left out.
    pub fn start() -> Option<Self> {
        let version = Command::new("livekit-server").arg("--version").output();
        if !version.is_ok_and(|version| version.status.success()) {
            assert!(
                std::env::var_os("VIBE_NEEDS_LIVEKIT").is_none(),
                "livekit-server is not installed"
            );
            eprintln!("SKIPPED: livekit-server is not installed");
            return None;
        }
        let ports = [free_port(), free_port(), free_port()];
        let mut server = Self {
            child: None,
            url: format!("ws://127.0.0.1:{}", ports[0]),
            ports,
        };
        server.launch();
        Some(server)
    }

    fn launch(&mut self) {
        let [port, tcp, udp] = self.ports;
        // The engine ignores the loopback interface, so media goes over this computer's address
        // in its network.
        let (address, key, secret) = (lan_address(), Self::KEY, Self::SECRET);
        let config = format!(
            "port: {port}\n\
             bind_addresses: [127.0.0.1]\n\
             rtc: {{ tcp_port: {tcp}, udp_port: {udp}, use_external_ip: false, node_ip: {address} }}\n\
             keys: {{ {key}: {secret} }}\n\
             logging: {{ level: error }}\n"
        );
        // Ends with the test's end of its input, however the test ended.
        let child = Command::new("sh")
            .args(["-c", "\"$@\" & cat > /dev/null; kill -9 $!", "sh"])
            .args(["livekit-server", "--config-body", &config])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("a shell");
        self.child = Some(child);
        let deadline = Instant::now() + Duration::from_secs(20);
        while !self.is_ready() {
            assert!(Instant::now() < deadline, "LiveKit did not become ready");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn is_ready(&self) -> bool {
        let Ok(mut stream) = TcpStream::connect((Ipv4Addr::LOCALHOST, self.ports[0])) else {
            return false;
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
        let request = "GET / HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
        let mut response = String::new();
        stream.write_all(request.as_bytes()).is_ok()
            && stream.read_to_string(&mut response).is_ok()
            && response.starts_with("HTTP/1.1 200")
    }

    /// Ends it without a goodbye, as a crash does.
    pub fn kill(&mut self) {
        if let Some(mut child) = self.child.take() {
            drop(child.stdin.take());
            let _ = child.wait();
        }
    }

    pub fn restart(&mut self) {
        self.kill();
        self.launch();
    }

    /// The settings that make a Vibe server move larger calls here.
    pub fn env(&self) -> [(&str, &str); 3] {
        [
            ("LIVEKIT_URL", &self.url),
            ("LIVEKIT_API_KEY", Self::KEY),
            ("LIVEKIT_API_SECRET", Self::SECRET),
        ]
    }
}

impl Drop for CallServer {
    fn drop(&mut self) {
        self.kill();
    }
}
