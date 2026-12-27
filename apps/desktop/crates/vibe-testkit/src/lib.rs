//! Starts `apps/server` from this repository, so the tests meet the real protocol.

mod call_server;
mod companion;
mod relay;

pub use call_server::CallServer;
pub use companion::Companion;
pub use relay::Relay;

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, TcpListener, TcpStream, UdpSocket};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use vibe_client::{ClientEvent, RoomClient, ServerConfig};

pub const WEB_ORIGIN: &str = "http://localhost:3000";

/// Ends the server when the test's end of its input closes, however the test ended.
const WITH_ITS_PARENT: &str =
    "data:text/javascript,process.stdin.on('end',()=>process.exit()).resume()";

fn free_port() -> u16 {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .and_then(|l| l.local_addr())
        .expect("a free port")
        .port()
}

/// This computer's address in its network. Choosing a route sends nothing.
fn lan_address() -> IpAddr {
    let probe = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).expect("a socket");
    probe
        .connect((Ipv4Addr::new(192, 0, 2, 1), 9))
        .expect("this computer is in a network");
    probe.local_addr().expect("an address").ip()
}

/// A Vibe server of its own for one test. Stopped when dropped, or when the test crashes.
pub struct TestServer {
    child: Option<Child>,
    port: u16,
    env: Vec<(String, String)>,
}

impl TestServer {
    pub fn start() -> Self {
        Self::with_env(&[])
    }

    pub fn with_env(env: &[(&str, &str)]) -> Self {
        let port = free_port();
        let env = env
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect();
        let mut server = Self {
            child: None,
            port,
            env,
        };
        server.launch();
        server
    }

    fn launch(&mut self) {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../server");
        let child = Command::new("node")
            .args([
                "--import",
                WITH_ITS_PARENT,
                "--import",
                "tsx",
                "src/index.ts",
            ])
            .current_dir(&dir)
            // Production's rules for origins; generous limits, because tests share one address.
            .envs([
                ("NODE_ENV", "test"),
                ("SERVER_HOST", "127.0.0.1"),
                ("PUBLIC_WEB_URL", WEB_ORIGIN),
                ("ALLOWED_ORIGINS", ""),
                ("ALLOWED_EXTENSION_ORIGINS", ""),
                ("ALLOW_MISSING_ORIGIN", "false"),
                ("IP_RATE_LIMIT_SCALE", "1000"),
                ("LOG_LEVEL", "error"),
                // Never the ones from somebody's `.env`.
                ("LIVEKIT_URL", ""),
                ("LIVEKIT_API_KEY", ""),
                ("LIVEKIT_API_SECRET", ""),
                ("STUN_URLS", ""),
                ("TURN_URLS", ""),
                ("TURN_SHARED_SECRET", ""),
            ])
            .env("SERVER_PORT", self.port.to_string())
            .envs(self.env.iter().map(|(k, v)| (k, v)))
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .expect("Node.js starts the server (run `pnpm install` first)");
        self.child = Some(child);
        let deadline = Instant::now() + Duration::from_secs(30);
        while !self.is_ready() {
            assert!(Instant::now() < deadline, "the server did not become ready");
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    fn is_ready(&self) -> bool {
        let Ok(mut stream) = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port)) else {
            return false;
        };
        let _ = stream.set_read_timeout(Some(Duration::from_secs(1)));
        let request = "GET /ready HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n";
        let mut response = String::new();
        stream.write_all(request.as_bytes()).is_ok()
            && stream.read_to_string(&mut response).is_ok()
            && response.starts_with("HTTP/1.1 200")
    }

    /// Ends the process without a goodbye, as a crash or a deployment does. Rooms are lost.
    pub fn kill(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    pub fn restart(&mut self) {
        self.kill();
        self.launch();
    }

    pub fn config(&self) -> ServerConfig {
        let server = format!("http://127.0.0.1:{}", self.port);
        ServerConfig::new(Some(WEB_ORIGIN), Some(&server)).expect("valid addresses")
    }

    pub fn client(&self) -> RoomClient {
        RoomClient::new(self.config())
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.kill();
    }
}

/// Polls until `check` is true. Panics with `what` after ten seconds.
pub async fn eventually(what: &str, check: impl FnMut() -> bool) {
    eventually_within(Duration::from_secs(10), what, check).await;
}

pub async fn eventually_within(limit: Duration, what: &str, mut check: impl FnMut() -> bool) {
    let deadline = Instant::now() + limit;
    while !check() {
        assert!(Instant::now() < deadline, "never happened: {what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

/// The next event that `pick` accepts. Panics after ten seconds.
pub async fn next_event<T>(
    events: &mut tokio::sync::mpsc::UnboundedReceiver<ClientEvent>,
    what: &str,
    mut pick: impl FnMut(ClientEvent) -> Option<T>,
) -> T {
    let wait = async {
        loop {
            let event = events.recv().await.expect("the client is alive");
            if let Some(found) = pick(event) {
                return found;
            }
        }
    };
    tokio::time::timeout(Duration::from_secs(10), wait)
        .await
        .unwrap_or_else(|_| panic!("never happened: {what}"))
}
