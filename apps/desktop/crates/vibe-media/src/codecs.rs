//! Which video codec to offer first.

use libwebrtc::MediaType;
use libwebrtc::peer_connection_factory::PeerConnectionFactory;
use libwebrtc::rtp_parameters::RtpCodecCapability;
use libwebrtc::rtp_transceiver::RtpTransceiver;
use vibe_protocol::quality::Codec;

/// Puts the preferred codec first. All the others stay in the offer, so a receiver that lacks it
/// still gets a picture.
pub(crate) fn prefer(factory: &PeerConnectionFactory, transceiver: &RtpTransceiver, codec: Codec) {
    let order = match NAMES.iter().find(|(named, _)| *named == codec) {
        Some((_, name)) => vec![*name],
        None => AUTOMATIC.to_vec(),
    };
    let mut codecs = factory.get_rtp_sender_capabilities(MediaType::Video).codecs;
    codecs.sort_by_key(|codec| (rank(codec, &order), !is_high_profile(codec)));
    if let Err(error) = transceiver.set_codec_preferences(codecs) {
        // The engine's own order then stays.
        tracing::debug!(kind = ?error.error_type, "codec preference refused");
    }
}

const NAMES: [(Codec, &str); 4] = [
    (Codec::H264, "H264"),
    (Codec::Vp8, "VP8"),
    (Codec::Vp9, "VP9"),
    (Codec::Av1, "AV1"),
];

/// Those that this engine can send.
pub(crate) fn supported(factory: &PeerConnectionFactory) -> Vec<Codec> {
    let codecs = factory.get_rtp_sender_capabilities(MediaType::Video).codecs;
    let has = |name: &str| codecs.iter().any(|codec| rank(codec, &[name]) == 0);
    let known = NAMES.iter().filter(|(_, name)| has(name));
    known.map(|(codec, _)| *codec).collect()
}

/// H.264 is what Macs and graphics cards encode in hardware, and 1080p at 60 frames is a lot for
/// a processor. The engine cannot be asked: it lists every codec as hardware on macOS, although
/// VP9 and AV1 then run on the processor.
const AUTOMATIC: [&str; 4] = ["H264", "VP9", "VP8", "AV1"];

fn rank(codec: &RtpCodecCapability, order: &[&str]) -> usize {
    let name = codec.mime_type.rsplit('/').next().unwrap_or_default();
    let helper = ["rtx", "red", "ulpfec", "flexfec-03"];
    if let Some(index) = order.iter().position(|o| o.eq_ignore_ascii_case(name)) {
        index
    } else if helper.iter().any(|h| h.eq_ignore_ascii_case(name)) {
        order.len() + 1
    } else {
        order.len()
    }
}

/// H.264 comes in several variants. The usual ones end at 720p30; "high" goes beyond 1080p60 and
/// looks better at the same size.
fn is_high_profile(codec: &RtpCodecCapability) -> bool {
    let parameters = codec.sdp_fmtp_line.as_deref().unwrap_or_default();
    parameters.contains("profile-level-id=64")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preferred_codec_leads_and_repair_formats_come_last() {
        let codec = |name: &str| RtpCodecCapability {
            channels: None,
            clock_rate: Some(90_000),
            mime_type: format!("video/{name}"),
            sdp_fmtp_line: None,
        };
        let mut codecs: Vec<_> = ["VP8", "rtx", "VP9", "H264", "red", "AV1"]
            .map(codec)
            .into();
        codecs.sort_by_key(|c| rank(c, &["H264", "VP9"]));
        let names: Vec<_> = codecs.iter().map(|c| c.mime_type.as_str()).collect();
        assert_eq!(
            names,
            [
                "video/H264",
                "video/VP9",
                "video/VP8",
                "video/AV1",
                "video/rtx",
                "video/red"
            ]
        );
    }
}
