//! STUN and TURN servers from the room's server.

use crate::engine::Engine;
use libwebrtc::peer_connection_factory::{
    ContinualGatheringPolicy, IceServer, IceTransportsType, RtcConfiguration,
};
use serde_json::json;
use vibe_client::RoomClient;
use vibe_protocol::signaling::IceServers;

/// TURN passwords are replaced this long before they expire.
const MARGIN_MS: u64 = 5 * 60_000;

/// Remembers the servers until their passwords are about to expire.
#[derive(Default)]
pub(crate) struct IceCache {
    known: Option<IceServers>,
    relay_only: bool,
}

impl IceCache {
    pub fn new(engine: &Engine) -> Self {
        Self {
            known: None,
            relay_only: engine.is_relay_only(),
        }
    }

    pub async fn get(&mut self, client: &RoomClient) -> RtcConfiguration {
        if self.is_stale(client.server_now()) {
            match client
                .request::<IceServers>("webrtc:ice-servers", json!({}))
                .await
            {
                Ok(servers) => self.known = Some(servers),
                // The last known ones may still work, and in one network none are needed.
                Err(error) => tracing::debug!(code = ?error.code, "no connection servers"),
            }
        }
        self.configuration()
    }

    fn configuration(&self) -> RtcConfiguration {
        let mut configuration = RtcConfiguration::default();
        if self.relay_only {
            configuration.ice_transport_type = IceTransportsType::Relay;
        }
        // As browsers do: the other side is told when all addresses have been sent.
        configuration.continual_gathering_policy = ContinualGatheringPolicy::GatherOnce;
        configuration.ice_servers = self
            .known
            .iter()
            .flat_map(|servers| &servers.ice_servers)
            .map(|server| IceServer {
                urls: server.urls.clone(),
                username: server.username.clone().unwrap_or_default(),
                password: server.credential.clone().unwrap_or_default(),
            })
            .collect();
        configuration
    }

    pub fn is_stale(&self, now: u64) -> bool {
        self.known.as_ref().is_none_or(|servers| {
            servers
                .expires_at
                .is_some_and(|at| at < now.saturating_add(MARGIN_MS))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_are_renewed_before_they_expire() {
        let cache = |expires_at| IceCache {
            known: Some(IceServers {
                ice_servers: Vec::new(),
                expires_at,
            }),
            relay_only: false,
        };
        assert!(IceCache::default().is_stale(0));
        assert!(!cache(None).is_stale(u64::MAX));
        assert!(!cache(Some(1_000_000)).is_stale(600_000));
        assert!(cache(Some(1_000_000)).is_stale(700_001));
    }
}
