use url::Url;

/// Which Vibe server this app talks to. Fixed when the app starts: an invitation can never
/// change it, so a session token is only ever sent here.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerConfig {
    /// Socket.IO server.
    pub server_url: Url,
    /// Web app: the origin of invitations, and the `Origin` the server's allowlist expects.
    pub web_url: Url,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{name} must be an http:// or https:// address.")]
pub struct ConfigError {
    name: &'static str,
}

const DEFAULT_WEB: &str = "http://localhost:3000";
const DEFAULT_SERVER: &str = "http://localhost:4000";

impl ServerConfig {
    /// `VIBE_WEB_URL` and `VIBE_SERVER_URL`. A deployment serves both from one address
    /// (docs/DECISIONS.md, D26), so setting only `VIBE_WEB_URL` is enough there. Without them,
    /// the address the app was packaged with counts, and then a local server.
    pub fn from_env() -> Result<Self, ConfigError> {
        let read = |name| {
            std::env::var(name)
                .ok()
                .filter(|v: &String| !v.trim().is_empty())
        };
        let (web, server) = (read("VIBE_WEB_URL"), read("VIBE_SERVER_URL"));
        if web.is_none() && server.is_none() {
            return Self::new(option_env!("VIBE_DEFAULT_WEB_URL"), None);
        }
        Self::new(web.as_deref(), server.as_deref())
    }

    pub fn new(web: Option<&str>, server: Option<&str>) -> Result<Self, ConfigError> {
        let web_url = parse(web.unwrap_or(DEFAULT_WEB), "VIBE_WEB_URL")?;
        let server_url = match (server, web) {
            (Some(server), _) => parse(server, "VIBE_SERVER_URL")?,
            (None, Some(_)) => web_url.clone(),
            (None, None) => parse(DEFAULT_SERVER, "VIBE_SERVER_URL")?,
        };
        Ok(Self {
            server_url,
            web_url,
        })
    }

    pub fn origin(&self) -> String {
        self.web_url.origin().ascii_serialization()
    }
}

fn parse(text: &str, name: &'static str) -> Result<Url, ConfigError> {
    Url::parse(text.trim())
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https") && url.host().is_some())
        .ok_or(ConfigError { name })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_development_uses_two_ports_and_a_deployment_one_address() {
        let local = ServerConfig::new(None, None).expect("valid");
        assert_eq!(local.server_url.as_str(), "http://localhost:4000/");
        assert_eq!(local.origin(), "http://localhost:3000");
        let hosted = ServerConfig::new(Some("https://vibe.example/"), None).expect("valid");
        assert_eq!(hosted.server_url, hosted.web_url);
        assert!(ServerConfig::new(Some("vibe.example"), None).is_err());
        assert!(ServerConfig::new(None, Some("ws://localhost:4000")).is_err());
    }
}
