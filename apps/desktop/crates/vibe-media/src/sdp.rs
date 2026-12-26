//! What each side asks the other's Opus encoder for, as in `packages/webrtc/src/sdp.ts`.

/// Stereo and a high bitrate, for the sound of a film.
pub(crate) fn ask_for_stereo(sdp: &str) -> String {
    set_opus_parameters(
        sdp,
        &[
            ("stereo", "1"),
            ("sprop-stereo", "1"),
            ("maxaveragebitrate", "256000"),
        ],
    )
}

/// One channel, repair of lost packets and silence that costs nothing, for voices.
pub(crate) fn ask_for_voice(sdp: &str) -> String {
    set_opus_parameters(
        sdp,
        &[("stereo", "0"), ("useinbandfec", "1"), ("usedtx", "1")],
    )
}

fn set_opus_parameters(sdp: &str, wanted: &[(&str, &str)]) -> String {
    let payload = sdp.lines().find_map(|line| {
        let (payload, codec) = line.strip_prefix("a=rtpmap:")?.split_once(' ')?;
        codec
            .to_ascii_lowercase()
            .starts_with("opus/48000/2")
            .then_some(payload)
    });
    let Some(payload) = payload else {
        return sdp.to_owned();
    };
    let (map, format) = (format!("a=rtpmap:{payload} "), format!("a=fmtp:{payload} "));
    let has_format = sdp.lines().any(|line| line.starts_with(&format));
    let mut out = String::with_capacity(sdp.len() + 80);
    for line in sdp.lines() {
        if let Some(existing) = line.strip_prefix(&format) {
            let mut parameters: Vec<(&str, &str)> = existing
                .split(';')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .map(|part| part.split_once('=').unwrap_or((part, "")))
                .collect();
            for (key, value) in wanted {
                match parameters.iter_mut().find(|(k, _)| k == key) {
                    Some(parameter) => parameter.1 = value,
                    None => parameters.push((key, value)),
                }
            }
            push_format(&mut out, &format, &parameters);
        } else {
            out.push_str(line);
            out.push_str("\r\n");
            if !has_format && line.starts_with(&map) {
                push_format(&mut out, &format, wanted);
            }
        }
    }
    out
}

fn push_format(out: &mut String, prefix: &str, parameters: &[(&str, &str)]) {
    out.push_str(prefix);
    for (index, (key, value)) in parameters.iter().enumerate() {
        if index > 0 {
            out.push(';');
        }
        out.push_str(key);
        out.push('=');
        out.push_str(value);
    }
    out.push_str("\r\n");
}

#[cfg(test)]
mod tests {
    use super::*;

    const SDP: &str = "v=0\r\nm=audio 9 UDP/TLS/RTP/SAVPF 111 63\r\n\
        a=rtpmap:111 opus/48000/2\r\na=fmtp:111 minptime=10;useinbandfec=0\r\n\
        a=rtpmap:63 red/48000/2\r\na=fmtp:63 111/111\r\n";

    #[test]
    fn parameters_are_replaced_or_added_and_the_rest_is_kept() {
        let voice = ask_for_voice(SDP);
        assert!(voice.contains("a=fmtp:111 minptime=10;useinbandfec=1;stereo=0;usedtx=1\r\n"));
        assert!(voice.contains("a=fmtp:63 111/111\r\n"));
        assert_eq!(voice.lines().count(), SDP.lines().count());
    }

    #[test]
    fn a_missing_line_is_added_right_after_its_codec() {
        let bare = "v=0\r\na=rtpmap:96 OPUS/48000/2\r\na=rtpmap:97 VP8/90000\r\n";
        assert_eq!(
            ask_for_stereo(bare),
            "v=0\r\na=rtpmap:96 OPUS/48000/2\r\n\
             a=fmtp:96 stereo=1;sprop-stereo=1;maxaveragebitrate=256000\r\n\
             a=rtpmap:97 VP8/90000\r\n"
        );
    }

    #[test]
    fn without_opus_nothing_changes() {
        assert_eq!(ask_for_stereo("v=0\r\nm=video\r\n"), "v=0\r\nm=video\r\n");
    }
}
