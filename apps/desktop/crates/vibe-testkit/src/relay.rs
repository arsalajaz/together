//! A TURN server in the test's own process. It checks the time-limited passwords that the real
//! Vibe server issues, by the same rule as coturn's `use-auth-secret`.

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use turn::Error;
use turn::auth::{AuthHandler, generate_auth_key};
use turn::relay::relay_static::RelayAddressGeneratorStatic;
use turn::server::Server;
use turn::server::config::{ConnConfig, ServerConfig};
use webrtc_util::vnet::net::Net;

pub struct Relay {
    server: Server,
    url: String,
}

impl Relay {
    /// The shared secret of the relay and the Vibe server.
    pub const SECRET: &str = "only-for-tests";

    pub async fn start() -> Self {
        // The engine ignores the loopback interface, so the relay is on this computer's address
        // in its network. Choosing a route sends nothing.
        let probe = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).expect("a socket");
        probe
            .connect((Ipv4Addr::new(192, 0, 2, 1), 9))
            .expect("this computer is in a network");
        let address = probe.local_addr().expect("an address").ip();
        let socket = tokio::net::UdpSocket::bind((address, 0))
            .await
            .expect("a free port");
        let url = format!("turn:{}?transport=udp", socket.local_addr().expect("bound"));
        let server = Server::new(ServerConfig {
            conn_configs: vec![ConnConfig {
                conn: Arc::new(socket),
                relay_addr_generator: Box::new(RelayAddressGeneratorStatic {
                    relay_address: address,
                    address: address.to_string(),
                    net: Arc::new(Net::new(None)),
                }),
            }],
            realm: "vibe.test".to_owned(),
            auth_handler: Arc::new(SharedSecret),
            channel_bind_timeout: Duration::ZERO,
            alloc_close_notify: None,
        })
        .await
        .expect("the relay starts");
        Self { server, url }
    }

    /// The settings that make a Vibe server hand out this relay.
    pub fn env(&self) -> [(&str, &str); 2] {
        [
            ("TURN_URLS", &self.url),
            ("TURN_SHARED_SECRET", Self::SECRET),
        ]
    }

    /// How many places are reserved now, and how many bytes went through them.
    pub async fn traffic(&self) -> (usize, usize) {
        let open = self
            .server
            .get_allocations_info(None)
            .await
            .expect("the relay runs");
        (open.len(), open.values().map(|a| a.relayed_bytes).sum())
    }
}

struct SharedSecret;

impl AuthHandler for SharedSecret {
    fn auth_handle(&self, username: &str, realm: &str, _: SocketAddr) -> Result<Vec<u8>, Error> {
        let expires = username
            .split_once(':')
            .and_then(|(expires, _)| expires.parse().ok())
            .map(Duration::from_secs)
            .ok_or_else(|| Error::Other("not a time-limited name".to_owned()))?;
        if expires < SystemTime::now().duration_since(UNIX_EPOCH)? {
            return Err(Error::Other("expired".to_owned()));
        }
        let key = ring::hmac::Key::new(
            ring::hmac::HMAC_SHA1_FOR_LEGACY_USE_ONLY,
            Relay::SECRET.as_bytes(),
        );
        let password = BASE64_STANDARD.encode(ring::hmac::sign(&key, username.as_bytes()));
        Ok(generate_auth_key(username, realm, &password))
    }
}
