//! Reading what someone pastes into "Join a room": a room id, or a link to a room.

use crate::ids::RoomId;
use url::{Origin, Url};

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum InviteError {
    #[error("Paste an invitation link to join.")]
    Empty,
    #[error("That doesn’t look like a Vibe invitation. Ask for the link again.")]
    NotAnInvite,
    /// The link is for another Vibe server. Only its host is kept: the rest is an invitation.
    #[error(
        "That invitation is for {host}, but this app is set up for {expected}. Open the link in a \
         browser, or start Vibe with VIBE_WEB_URL set to that address."
    )]
    OtherServer { host: String, expected: String },
}

/// Accepts a 22-character room id, or `<web origin>/room/<id>` for the configured origin only.
/// An invitation never chooses which server the app talks to.
pub fn parse_invite(input: &str, web_url: &Url) -> Result<RoomId, InviteError> {
    let input = input.trim();
    if input.is_empty() {
        return Err(InviteError::Empty);
    }
    if let Some(id) = RoomId::parse(input) {
        return Ok(id);
    }
    let url = Url::parse(input).map_err(|_| InviteError::NotAnInvite)?;
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() {
        return Err(InviteError::NotAnInvite);
    }
    if url.origin() != web_url.origin() {
        return Err(InviteError::OtherServer {
            host: host_of(&url),
            expected: host_of(web_url),
        });
    }
    let segments: Vec<&str> = url
        .path_segments()
        .map(|s| s.filter(|part| !part.is_empty()).collect())
        .unwrap_or_default();
    match segments.as_slice() {
        ["room", id] => RoomId::parse(id).ok_or(InviteError::NotAnInvite),
        _ => Err(InviteError::NotAnInvite),
    }
}

/// The link to send someone. Same format as the website's.
pub fn invite_link(web_url: &Url, room: &RoomId) -> String {
    format!(
        "{}/room/{}",
        web_url.origin().ascii_serialization(),
        room.as_str()
    )
}

fn host_of(url: &Url) -> String {
    match url.origin() {
        Origin::Tuple(scheme, host, port) => {
            let default = matches!((scheme.as_str(), port), ("http", 80) | ("https", 443));
            if default {
                host.to_string()
            } else {
                format!("{host}:{port}")
            }
        }
        Origin::Opaque(_) => "another address".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "abcdefghijklmnopqrst_-";

    fn web() -> Url {
        Url::parse("http://localhost:3000").expect("valid")
    }

    #[test]
    fn accepts_ids_and_links_of_the_configured_origin() {
        for text in [
            ID.to_owned(),
            format!("  {ID}\n"),
            format!("http://localhost:3000/room/{ID}"),
            format!("http://localhost:3000/room/{ID}/"),
            format!("http://LOCALHOST:3000/room/{ID}?from=chat#x"),
        ] {
            assert_eq!(
                parse_invite(&text, &web()).expect("valid").as_str(),
                ID,
                "{text}"
            );
        }
    }

    #[test]
    fn default_ports_are_the_same_origin() {
        let web = Url::parse("https://vibe.example").expect("valid");
        assert!(parse_invite(&format!("https://vibe.example:443/room/{ID}"), &web).is_ok());
        assert!(parse_invite(&format!("http://vibe.example/room/{ID}"), &web).is_err());
    }

    #[test]
    fn rejects_other_servers_with_guidance_and_without_the_room_id() {
        let error = parse_invite(&format!("https://evil.example/room/{ID}"), &web())
            .expect_err("other origin");
        let InviteError::OtherServer { host, expected } = &error else {
            panic!("{error:?}");
        };
        assert_eq!(
            (host.as_str(), expected.as_str()),
            ("evil.example", "localhost:3000")
        );
        assert!(!error.to_string().contains(ID));
        // Look-alikes: the configured origin as user info, as a prefix, or on another port.
        for text in [
            format!("http://localhost:3000@evil.example/room/{ID}"),
            format!("http://localhost:3000.evil.example/room/{ID}"),
            format!("http://localhost:4000/room/{ID}"),
        ] {
            assert!(parse_invite(&text, &web()).is_err(), "{text}");
        }
    }

    #[test]
    fn rejects_everything_else() {
        assert_eq!(parse_invite("  ", &web()), Err(InviteError::Empty));
        for text in [
            "hello",
            "http://localhost:3000/",
            "http://localhost:3000/room/short",
            "http://localhost:3000/extension",
            "file:///room/abcdefghijklmnopqrst_-",
            "javascript:alert(1)",
        ] {
            assert_eq!(
                parse_invite(text, &web()),
                Err(InviteError::NotAnInvite),
                "{text}"
            );
        }
    }

    #[test]
    fn links_round_trip() {
        let id = RoomId::parse(ID).expect("valid");
        let link = invite_link(&web(), &id);
        assert_eq!(link, format!("http://localhost:3000/room/{ID}"));
        assert_eq!(parse_invite(&link, &web()), Ok(id));
    }
}
