# Audio and video calls (WebRTC)

Everyone in a room can join its call: voice and camera, alongside either viewing mode. Calls use native WebRTC, peer to peer, the same way as screen sharing ([WEBRTC.md](WEBRTC.md)). The Together server only keeps track of who is in the call and relays signaling. **It never receives, proxies or records media.**

> **Verification status:**
>
> - The end-to-end tests (`apps/web/e2e/call.spec.ts`) run two real participants in Chromium with Chrome's fake camera and microphone. They assert that camera frames are decoded and microphone audio arrives in both directions. They also cover muting, the camera off and back on, leaving, a call running next to a screen share, and a reload during a call.
> - Not verified: real cameras and microphones, echo behaviour with speakers, more than two people, TURN relaying, and browsers other than Chromium. These need the manual checklist in [TESTING.md](TESTING.md#calls).

## Using it

- **Join:** _Call_ in the header starts the room's call. While a call is running, the button shows how many people are in it (_Join · 2_), and the others see a "… started a call" notice with a _Join_ button.
- **Microphone and camera:** you join with the microphone and camera you last used. If one can't be used (no device, permission denied, in use by another app), you join without it and a notice says why.
- **Controls** (next to the video tiles):
  - _Mute_ keeps the microphone open and sends silence, so unmuting is instant.
  - _Camera off_ releases the camera, so its light goes off; turning it on asks for it again.
  - The arrow menu switches microphone or camera. The choice is remembered.
  - _Leave call_.
- **Tiles:** yourself first (mirrored), then everyone else in the order they joined. A tile shows the camera, or initials when the camera is off. It also shows a muted icon, a green ring while that person is speaking, and _Connecting_ / _Reconnecting_ / _Can’t connect_. Tiles shrink while a screen share is live and hide in theater mode. Voices keep playing either way.
- **People list:** a microphone icon marks who is in the call, crossed out when they are muted.
- **Headphones:** in a watch party the show's sound comes out of everyone's speakers. Browsers cancel the call's own audio from your microphone, but not necessarily a Netflix tab or a shared screen, which can then echo to the others. Headphones (or muting while you're not talking) avoid it.

## Topology

A **full mesh**: each member keeps one `RTCPeerConnection` to every other member, sending their microphone and camera and receiving the other person's. A call holds at most **8 people** (`LIMITS.callMembersMax`). Each member's upload and encoding work grows with every other member, so the camera's bitrate and resolution go down as the call grows:

| Other members | Camera per connection     | Upload for camera (total) |
| ------------- | ------------------------- | ------------------------- |
| 1             | up to 720p · 30, 1.5 Mbps | 1.5 Mbps                  |
| 2             | up to 720p · 30, 1 Mbps   | 2 Mbps                    |
| 3–4           | up to 480p · 30, 600 kbps | 1.8–2.4 Mbps              |
| 5–7           | up to 360p · 24, 350 kbps | 1.75–2.45 Mbps            |

Voice adds about 32 kbps per connection (Opus, mono, with echo cancellation, noise suppression and automatic gain control). Voice has high network priority, so under congestion the picture degrades before the sound does.

Call connections are **separate from screen-sharing connections**. Two people in a call while one of them shares a screen have two connections between them: the call's (both ways) and the share's (presenter to viewer). Each keeps its own lifecycle, codec settings and recovery.

## Code map

| File                                      | Contents                                                                                     |
| ----------------------------------------- | -------------------------------------------------------------------------------------------- |
| `packages/webrtc/src/call.ts`             | `CallSession` (the mesh), `captureCallMedia()`, voice and camera constraints, encoding tiers |
| `packages/webrtc/src/signaling.ts`        | `webrtc:*` signaling shared with screen sharing; ICE server cache                            |
| `packages/webrtc/src/peer-session.ts`     | `PeerSession`: perfect negotiation; `beforeAnswer` and `opusStereo` are used by calls        |
| `packages/webrtc/src/audio-level.ts`      | Microphone level meter (the local "speaking" ring)                                           |
| `apps/server/src/rooms/room-service.ts`   | `joinCall`, `leaveCall`, `updateCallMedia`, call grace period, call signaling rules          |
| `apps/web/services/call-service.ts`       | Web app glue: join, leave, mute, camera, devices; leaves a seat left behind by a reload      |
| `apps/web/components/room/call-strip.tsx` | Tiles and controls                                                                           |
| `apps/web/components/room/call-audio.tsx` | Plays every member's voice, independent of the tiles                                         |

## State and events

The call is part of room state: `room.call = { sessionId, members[], startedAt }`. Each member has `participantId`, `audio` (microphone on), `video` (camera on) and `joinedAt`. The call is independent of the viewing mode: switching modes, starting a share or ending one does not affect it.

| Event               | Direction       | Payload / result                                                             |
| ------------------- | --------------- | ---------------------------------------------------------------------------- |
| `call:join`         | client → server | `{ audio, video }` → the call state. Starts the call if it is empty          |
| `call:leave`        | client → server | `{}`. The call ends (session id cleared) when its last member leaves         |
| `call:media:update` | client → server | `{ audio, video }`: mute, unmute, camera on or off                           |
| `call:state`        | server → room   | `{ call }`, plus the usual `room:state`                                      |
| `webrtc:*`          | both            | The screen-sharing signaling events, with the call's `sessionId` (see below) |

Server rules:

- Only a **web client** can join a call. The extension never takes part, so call signaling is always addressed to `{ participantId, client: "web" }`.
- `call:join` from someone already in the call updates their flags. A client that reconnected uses this to reclaim its seat.
- A full call answers `CALL_FULL`. `call:media:update` from a non-member answers `NOT_IN_CALL`.
- Each new call gets a new random `sessionId` (96 bits, like a screen-sharing session's).

## Signaling

Calls reuse the `webrtc:offer/answer/ice-candidate/restart/disconnect` events and their validation, size limits, rate limit and log redaction. The `sessionId` decides which rules apply:

- **The current call's session id:** relayed only between the **web clients of two call members**. A member cannot signal someone outside the call, and an outsider cannot signal a member.
- **The current screen share's session id:** the presenter rules from [WEBRTC.md](WEBRTC.md#signaling-rules-enforced-by-the-server).
- **Any other id:** `NO_ACTIVE_SESSION`.

Client sessions filter incoming signals by session id, so the call and a screen share never see each other's messages.

## Connections

For each pair of members, **the one with the smaller participant id offers**. It is the impolite peer in perfect negotiation, and it picks the pair's `connectionId`, like a screen-share presenter. The other side is polite. It answers and, like a screen-share viewer, asks for a fresh connection when none arrives.

1. When a member appears in the room state, the offering side creates a peer connection with two `sendrecv` transceivers, audio then video. They carry the microphone and camera, or no track when one is off. The camera's encoder limits are set before the first offer.
2. The answering side receives the offer with a new connection id. It replaces any older connection and, before answering (`PeerSession`'s `beforeAnswer`), attaches its own microphone and camera to the offered transceivers. The answer therefore already sends in both directions. Unlike screen sharing, the answer does not ask for stereo, high-bitrate Opus.
3. Both sides trickle ICE candidates. Once connected, the camera's encoder limits for the current call size and the voice priority are applied.
4. Both media lines always exist. Mute, camera on/off and device switches only call `track.enabled` or `RTCRtpSender.replaceTrack()` and **never renegotiate**.
5. Outgoing tracks share one msid, so receivers keep voice and picture in sync.

### Recovery

- **ICE restart:** as for screen sharing. After 4 s `disconnected`, or on `failed`, the offering side restarts ICE, or the answering side asks it to (at most 5 automatic restarts).
- **Answering side watchdog (every second):**
  - no offer after 3 s: it asks for a connection (`webrtc:restart` with the placeholder id `00000000`);
  - not connected after 10 s: it asks again;
  - if its connection is `failed` or `disconnected` at that point, it drops it first and asks for a fresh one.
- **Offering side:** it rebuilds a connection that is still not up after 15 s. Normally the answering side has asked first.
- **Signals before the join acknowledgement:** an offer can arrive between the server adding a member and the member's `call:join` acknowledgement. It is kept and handled once the join completes.

### Disconnects and reloads

- **Socket drops:** a member whose web client disconnects **keeps their seat for `CALL_RECONNECT_GRACE_SECONDS`** (default 20 s). The other members keep their peer connections, which often survive a short signaling outage. On reconnect the client sends `call:join` again to reclaim the seat. It then asks for fresh connections where its own did not survive. If the seat was already given up, it joins again; if the call is full by then, it leaves.
- **Reload or tab close:** the page sends `call:leave` when it goes away (`pagehide`). If that message is lost, the reloaded page sees its participant still in the call without a local call session, and leaves for it. Either way the others don't wait for the grace period, and nobody rejoins a call without clicking _Join_.
- **Leaving or being removed from the room** removes the call seat at once.

## Privacy

- The microphone and camera are requested **only when you click Join call** (or turn one on). The camera is released whenever it is off. The `Permissions-Policy` allows `camera` and `microphone` for the app's own origin only.
- As with screen sharing, peer-to-peer connections expose each member's IP address to the other members of the call ([SECURITY.md](SECURITY.md#network-address-exposure-important)). A TURN relay sees encrypted packets and connection metadata only.
- Device choices are stored in the browser's `localStorage`. Browsers make device ids specific to each site.

## Limitations

- Mesh: each member's upload and CPU grow with the call size; 8 people at most.
- No per-person volume, no moderation (mute others, remove from the call only), no blur or background effects, and no picture-in-picture for call tiles.
- Echo from speakers playing the show (see [Headphones](#using-it)).
- Speaking detection uses fixed thresholds: very quiet microphones may not light up the ring, and loud background noise can.
- iOS and Firefox should work (standard APIs throughout) but have not been tested.
