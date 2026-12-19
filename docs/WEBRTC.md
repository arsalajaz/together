# Screen sharing (WebRTC)

Screen Sharing mode sends one presenter's tab, window or screen, with audio where possible, to everyone else in the room over native WebRTC. Calls (voice and camera) use the same signaling and recovery on their own connections; see [CALLS.md](CALLS.md). The Vibe server only relays signaling messages and hands out ICE configuration. **It never receives, proxies or records media.**

> **Verification status:**
>
> - The end-to-end tests run a real presenter and a real viewer in Chromium, using Chrome's synthetic capture source (`--use-fake-ui-for-media-stream`, `--auto-select-desktop-capture-source`). They assert that decoded video frames, a resolution and a bitrate reach the viewer.
> - Not verified: real desktop capture, system audio, TURN relaying and cross-network connections. These need the manual checklist in [TESTING.md](TESTING.md).

## Topology

A **mesh, one-to-many**: the presenter keeps one `RTCPeerConnection` per viewer, and viewers send nothing but RTCP. A room holds at most 16 participants (default limit 8, default capacity 2), so this stays practical. The presenter's upload, however, grows with each viewer (see [Bandwidth](#bandwidth)).

```text
        ┌──────────── presenter ────────────┐
        │ captured MediaStream              │
        │  ├─ PeerSession → viewer 1        │══ SRTP (direct or via TURN) ══► viewer 1
        │  ├─ PeerSession → viewer 2        │══════════════════════════════► viewer 2
        │  └─ …                             │
        └───────────────────────────────────┘
                   ▲  offers / answers / ICE candidates (Socket.IO, relayed, never stored)
                   ▼
              Vibe server
```

An SFU (selective forwarding unit) would avoid the presenter's upload growing with each viewer, but would put media through a server. That conflicts with the "server never proxies media" requirement, so it is out of scope (see [DECISIONS.md](DECISIONS.md)).

## Code map

| File                                                   | Contents                                                                             |
| ------------------------------------------------------ | ------------------------------------------------------------------------------------ |
| `packages/webrtc/src/capture.ts`                       | `captureDisplay()` (`getDisplayMedia` with Chrome picker hints), `sourceFromTrack()` |
| `packages/webrtc/src/peer-session.ts`                  | `PeerSession`: perfect negotiation, ICE restart, candidate queueing                  |
| `packages/webrtc/src/screen-share.ts`                  | `PresenterSession`, `ViewerSession`                                                  |
| `packages/webrtc/src/signaling.ts`                     | Signaling transport (shared with calls), ICE server cache                            |
| `packages/webrtc/src/quality.ts`                       | Capture constraints, encoder parameters, upload estimate                             |
| `packages/webrtc/src/codecs.ts`                        | Codec detection, hardware-aware ranking, `setCodecPreferences`                       |
| `packages/webrtc/src/sdp.ts`                           | Opus stereo and bitrate parameters                                                   |
| `packages/webrtc/src/stats.ts`                         | `getStats()` parsing, connection classification, `StatsCollector`                    |
| `apps/web/services/screen-share-service.ts`            | Web app glue: starts and stops sessions, feeds Zustand stores                        |
| `apps/extension/entrypoints/offscreen/session-host.ts` | Extension glue: tab capture through `chrome.tabCapture`                              |

## Session lifecycle

1. **Start.** The presenter calls `screen:start` with its capture source and quality settings. The server checks:
   - the room is in Screen Sharing mode;
   - nobody else is presenting. Only one share runs per room; a second presenter gets `PRESENTER_ACTIVE`.

   It then creates a `sessionId` owned by that presenter's **client** (web or extension) and broadcasts `screen:state`. To hand over, the owner or the current presenter uses _Invite to present_ in the participant list. The current share then ends and the invited person sees a prompt to share. _Host-only controls_ apply to playback and mode changes, not to presenting.

2. **Viewers connect.** Every other participant's client creates a `ViewerSession`. The viewer asks the presenter for a connection (`webrtc:restart` with the placeholder connection id `00000000`).
3. **Offer and answer.** For each viewer, the presenter:
   - creates a `PeerSession` (impolite side) with a fresh random `connectionId`;
   - adds two `sendonly` transceivers (video and audio);
   - sets the video encoder limits (`sendEncodings`: bitrate, frame rate, scaling) so bandwidth probing aims for the preset from the start;
   - applies codec preferences and sends the offer.

   The viewer (polite side) answers, and both sides trickle ICE candidates.

4. **Streaming.** When a connection reaches `connected`, the presenter applies the full encoder parameters to the senders (bitrate, frame rate, scaling, degradation preference) and the audio bitrate.
5. **Stop.** The share ends when any of these happens:
   - the presenter clicks _Stop_;
   - the captured track ends (the browser's "Stop sharing" bar, or the shared window closes);
   - the owner ends it;
   - the room switches mode;
   - the presenter's reconnect grace expires.

   The server broadcasts `screen:state` with no session, and every peer connection closes.

### Signaling rules enforced by the server

- Every `webrtc:*` message must name the current `sessionId`. One side must be the session's presenter client and the other a connected client of another participant in the same room.
- The server validates and relays only these: SDP (≤ 48,000 characters), ICE candidates (≤ 2,048 characters), and restart and disconnect notices. They are sent to the addressed client and **never stored or logged** (SDP and candidates are redacted from logs).
- Signaling has its own per-socket token-bucket rate limit, and all Socket.IO messages are capped at 96 KB.

### Connection ids

Every peer connection pair has a `connectionId` chosen by the presenter. Each side ignores signaling messages for any other id. When a viewer reloads, or its connection breaks beyond repair, it asks for a fresh connection instead of renegotiating a dead one. The presenter then discards the old peer and creates a new one with a new id. Stale candidates and answers can therefore never corrupt a new connection.

## Perfect negotiation and recovery

`PeerSession` implements the standard WebRTC "perfect negotiation" pattern:

- **Offer collisions:** the impolite peer (presenter) ignores an incoming offer during its own offer; the polite peer (viewer) rolls back and accepts.
- **Candidate queueing:** candidates that arrive before the remote description are queued.
- **ICE restart:**
  - When `connectionState` stays `disconnected` for 4 s, or becomes `failed`, the presenter calls `restartIce()`; a viewer asks the presenter to do so (`webrtc:restart`).
  - At most 5 automatic restarts, reset after each successful connection.
- **Viewer watchdog:**
  - Every second the viewer checks its state.
  - If no offer arrives within 3 s, or the connection is still not connected after 10 s, it requests a fresh connection.
  - The UI shows _Connecting_, _Reconnecting_ or _Failed_; _Failed_ has a **Retry** button.
- **Presenter disconnects:** the session survives for `PRESENTER_RECONNECT_GRACE_SECONDS` (default 20 s). If the presenter reconnects within that time, viewers reconnect automatically; otherwise the share ends.
- **Changing the source:** _Change source_ opens the picker again and swaps tracks with `RTCRtpSender.replaceTrack()`. Both transceivers always exist, so switching between a source with audio and one without needs no renegotiation.

## Capture

### Web app (`getDisplayMedia`)

The picker offers _Browser tab_, _Window_ and _Entire screen_ buttons. Each pre-selects a surface type (`displaySurface`), but the browser's own picker always has the final say. The request also includes:

- `systemAudio: "include"` (when audio is on) and `surfaceSwitching: "include"` (Chrome's "share this tab instead");
- `selfBrowserSurface: "exclude"` (prevents capturing the Vibe tab itself, which would create a feedback loop);
- `suppressLocalAudioPlayback: false` (the presenter keeps hearing the shared tab).

Audio constraints turn off echo cancellation, noise suppression and automatic gain control. They ask for 2 channels at 48 kHz, which suits music and films rather than voice.

What browsers actually capture:

| Source             | Video | Audio                                                                                                   |
| ------------------ | ----- | ------------------------------------------------------------------------------------------------------- |
| Tab (Chrome, Edge) | yes   | yes, tab audio                                                                                          |
| Window             | yes   | no on macOS; on Windows Chrome may offer system audio                                                   |
| Entire screen      | yes   | Windows and ChromeOS: system audio; macOS 14.2 and later in recent Chrome versions; Linux: usually none |
| Firefox / Safari   | yes   | limited or none                                                                                         |

The presenter view shows whether an audio track was captured and lets the presenter mute it.

### Extension (`chrome.tabCapture`)

The popup's _Share this tab_ gets a stream id with `tabCapture.getMediaStreamId({ targetTabId })`. That call relies on the `activeTab` grant from the user opening the popup on that tab. The **offscreen document** turns the id into a stream with `getUserMedia({ chromeMediaSource: "tab" })` and runs the `PresenterSession`. Tab capture mutes the tab locally, so the offscreen document plays the captured audio back through an `AudioContext`. Closing the popup does not stop the share; Chrome shows its usual "sharing this tab" indicator.

## Quality

Presets are defined in `packages/shared/src/quality.ts`. They are **targets, not guarantees**: the browser adapts to CPU load, network capacity and the source.

| Preset                   | Resolution | FPS | Video bitrate target |
| ------------------------ | ---------- | --- | -------------------- |
| 480p · 30                | 854×480    | 30  | 1 Mbps               |
| 720p · 30                | 1280×720   | 30  | 2.5 Mbps             |
| 720p · 60                | 1280×720   | 60  | 4 Mbps               |
| 1080p · 30               | 1920×1080  | 30  | 5 Mbps               |
| **1080p · 60** (default) | 1920×1080  | 60  | 8 Mbps               |
| 1440p · 30               | 2560×1440  | 30  | 10 Mbps              |
| 1440p · 60               | 2560×1440  | 60  | 15 Mbps              |
| 4K · 30                  | 3840×2160  | 30  | 18 Mbps              |
| 4K · 60                  | 3840×2160  | 60  | 25 Mbps              |

The presenter can change, even while sharing:

- **Preset:** capture constraints use `ideal` and `max` values, so the capture is never upscaled.
- **Priority:**

  | Priority | `degradationPreference` | Track `contentHint` | Best for     |
  | -------- | ----------------------- | ------------------- | ------------ |
  | Balanced | `balanced`              | none                | general use  |
  | Motion   | `maintain-framerate`    | `motion`            | video, games |
  | Clarity  | `maintain-resolution`   | `detail`            | text, slides |

- **Bitrate cap:** lowers the preset's target (250 kbps to 50 Mbps).
- **Codec:** _Auto_, H.264, VP8, VP9 or AV1. The list shows only codecs this browser supports.
  - _Auto_ asks `navigator.mediaCapabilities.encodingInfo` which codecs encode the preset smoothly and power-efficiently (usually meaning hardware), and prefers those. It falls back to the browser's default order.
  - A codec choice is applied with `setCodecPreferences`. When the codec order changes, existing connections get a new offer (no ICE restart, so the transport and its bandwidth estimate are kept). The picture can stall briefly while the new codec starts.

Encoder parameters are applied to each sender as `maxBitrate`, `maxFramerate` and `scaleResolutionDownBy`, computed from the actually captured size. Preset, priority and bitrate changes take effect live, without renegotiation. If the browser rejects them, the presenter logs a console warning.

What viewers actually get is still bounded by:

- **The source:** a tab or window smaller than the preset is never upscaled, so presets above its size look the same.
- **Bandwidth and CPU:** with _Balanced_ or _Motion_, the encoder lowers the resolution when the bitrate or CPU can't sustain the preset; with _Clarity_ it drops the frame rate instead. The presenter's viewer list shows `limited by bandwidth` or `limited by cpu` when this happens.

**Audio:** Opus, stereo, 192 kbps sender bitrate. `stereo=1`, `sprop-stereo=1` and `maxaveragebitrate` are set in the SDP. The audio sender has high network priority.

### Bandwidth

The presenter uploads one copy per viewer. The quality picker shows an estimate: video target plus 192 kbps audio, multiplied by the number of viewers. For example, 1080p60 to 3 viewers is about 25 Mbps of upload.

Viewers on slow links lower the presenter's bitrate for themselves through congestion control; other viewers are unaffected. A presenter on a slow uplink should pick a lower preset.

## NAT traversal: STUN and TURN

- On first use, each client asks the server for ICE servers (`webrtc:ice-servers`) and refreshes them 5 minutes before the TURN credentials expire.
- **STUN** URLs come from `STUN_URLS`. When that is empty, they are derived from the plain `turn:` URLs, because coturn also answers STUN. No third-party STUN server is used unless you configure one.
- **TURN** credentials use the TURN REST API scheme that coturn's `use-auth-secret` supports:
  - username: `<expiry unix time>:<participant id>`;
  - password: `base64(HMAC-SHA1(TURN_SHARED_SECRET, username))`;
  - valid for `TURN_CREDENTIAL_TTL_SECONDS` (default 1 hour). The shared secret never leaves the server.
- With neither STUN nor TURN configured, only peers on the same network (host candidates) can connect.
- Media is always encrypted (DTLS-SRTP), including when relayed: the TURN server sees encrypted packets and connection metadata only.

Setup instructions are in [DEPLOYMENT.md](DEPLOYMENT.md#5-turn-coturn).

## Statistics

`StatsCollector` polls `getStats()` once per second for each peer connection. It reports:

- **Video:** resolution, frame rate, bitrate, codec, packet loss, jitter, dropped frames, and `qualityLimitationReason` (presenter side: `bandwidth` or `cpu`).
- **Audio:** bitrate, packet loss, jitter, codec.
- **Connection:** round-trip time, available outgoing bitrate, and whether the path is **direct** or **relayed (TURN)**. Only candidate _types_ are read; IP addresses and ports are never exposed in the UI or the diagnostics export.

Where it appears:

- **Header indicator:** a simplified level (_Excellent_, _Good_, _Fair_, _Poor_, _Reconnecting_, _Disconnected_) from RTT, packet loss and the frame rate relative to the target.
- **Viewer overlay:** the _Connection details_ button shows the full numbers.
- **Presenter:** each viewer's state and outbound numbers.
- **Diagnostics:** turning on _Show connection details_ in Settings → Advanced adds a panel to the people panel, and drift, resolution and bitrate to the people list and the presenter's viewer list. The panel's contents can be copied for bug reports.

## Playback on the viewer

- Autoplay: first tries unmuted playback, then muted playback with an _Unmute_ prompt, then a _Click to play_ prompt. A user gesture is always required before sound plays where the browser demands one.
- Controls: volume and mute, picture-in-picture, theater mode, fullscreen. Keyboard shortcuts: `f` fullscreen, `m` mute, `t` theater. The controls hide while idle.
- Viewers send nothing back on the share's connection. To talk, people join the room's call ([CALLS.md](CALLS.md)), which runs on separate connections.

### Optional video enhancement

Use **Enhance** (the sparkles button on narrow screens) in the viewer controls to turn automatic screen share enhancement on or off. It starts off and the browser remembers the choice on this device. **Connection details** shows the active mode alongside the original incoming resolution. The presenter, other viewers and Netflix playback are unaffected. [Incoming cameras](CALLS.md#enhance-incoming-cameras) have a separate setting in the call.

The original video keeps decoding and playing audio. A WebGPU canvas covers the picture only after rendering a frame. The viewer measures GPU completion time and missed frames, starting with edge-aware smoothing, motion-sensitive temporal denoising and limited sharpening. When the fitted picture needs at least 10% enlargement on the display, the viewer can run WebSR before these filters. It tries Small, Medium and Large in turn while there is time left between frames. The 2× networks are limited to sources up to 1080p by pixel count, with a maximum output of 4K by pixel count.

The viewer drops to lighter processing under load. If the weights fail to load it keeps the filters. It shows the original video in picture-in-picture, on unsupported devices, when GPU work stalls or fails, or when even filters cannot keep up. Turning enhancement off releases the GPU resources without reconnecting. Try toggling it back on to retry after a failure.

The web app serves the [WebSR real-life Anime4K weights](https://github.com/sb2702/websr/tree/176323d633b19d3e5e374d01d51affdbc5d7ba54/weights/anime4k) from `apps/web/public/websr/` with the upstream MIT license. The viewer loads the library and individual models on demand. No video frames leave the viewer for processing.

## Limitations

- Presenter upload grows linearly with viewers (mesh).
- Changing the codec while sharing (or the preset, in _Auto_ codec mode, when it changes the codec ranking) renegotiates every connection, which can cause a short stall.
- Netflix and other DRM-protected tabs usually capture as black frames. Use Netflix Party mode for Netflix.
- Safari and Firefox can view streams but capture options and audio are limited. The extension is Chrome-only.
- On iOS, browsers cannot share their screen. iPhones and iPads can only view.
