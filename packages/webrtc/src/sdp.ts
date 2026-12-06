/**
 * Enables stereo Opus and a higher average bitrate for shared media audio.
 * The receiver advertises `stereo=1` so the sender encodes both channels.
 */
export function enableOpusStereo(sdp: string, maxAverageBitrate = 256_000): string {
  const match = /a=rtpmap:(\d+) opus\/48000\/2/i.exec(sdp);
  if (!match) return sdp;
  const payloadType = match[1];
  const fmtpPattern = new RegExp(`^a=fmtp:${payloadType} (.*)$`, "m");
  const params: Record<string, string> = {
    stereo: "1",
    "sprop-stereo": "1",
    maxaveragebitrate: String(maxAverageBitrate),
  };
  const existing = fmtpPattern.exec(sdp);
  if (existing) {
    const current = new Map(
      (existing[1] ?? "")
        .split(";")
        .map((part) => part.trim())
        .filter(Boolean)
        .map((part) => {
          const [key, value = ""] = part.split("=");
          return [key!.trim(), value.trim()] as const;
        }),
    );
    for (const [key, value] of Object.entries(params)) current.set(key, value);
    const line = `a=fmtp:${payloadType} ${[...current].map(([k, v]) => `${k}=${v}`).join(";")}`;
    return sdp.replace(fmtpPattern, line);
  }
  const rtpmapLine = new RegExp(`^(a=rtpmap:${payloadType} opus/48000/2.*)$`, "im");
  const line = `a=fmtp:${payloadType} ${Object.entries(params)
    .map(([k, v]) => `${k}=${v}`)
    .join(";")}`;
  return sdp.replace(rtpmapLine, `$1\r\n${line}`);
}
