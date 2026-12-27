# Audio and video calls (WebRTC)

Everyone in a room can join its call: voice and camera, alongside either viewing mode. A call of two uses native WebRTC, peer to peer, the same way as screen sharing ([WEBRTC.md](WEBRTC.md)). When a [LiveKit](https://livekit.io) server is configured, a call of three or more moves to it, so that each member sends their camera once instead of once per person ([Calls of three or more](#calls-of-three-or-more-livekit)). The Vibe server only keeps track of who is in the call, relays signaling and signs LiveKit access. **It never receives, proxies or records media.**

> **Verification status:**
>
> - The end-to-end tests (`apps/web/e2e/call.spec.ts`) run two real participants in Chromium with Chrome's fake camera and microphone. They assert that camera frames are decoded and microphone audio arrives in both directions. They also cover muting, the camera off and back on, leaving, a call running next to a screen share, and a reload during a call.
> - The [call quality tests](TESTING.md#call-quality) check healthy sender limits, thumbnail changes, Audio only, automatic recovery and competing screen share traffic. The fast browser tests inject loss into browser statistics. The [Linux call lab](CALL-LAB.md) also drops real packets and limits bandwidth between isolated callers.
> - Layouts: the rules are unit tested (`apps/web/test/call-layout.test.ts`), and the end-to-end tests drive the two-person view, swapping, dragging the floating tile, the grid, strip placement and resizing, a share beside the cameras, presenting from the call, full screen (with the stream settings dialog and menus working inside it) and the picture-in-picture window.
> - LiveKit (`apps/web/e2e/livekit.spec.ts`, run against a real LiveKit server when `LIVEKIT_*` is set, see [TESTING.md](TESTING.md#calls-on-livekit)): three participants move to LiveKit, every one sees and hears the others through it, and the two left go back to peer to peer after the third leaves, still seeing each other. It passes with and without `LIVEKIT_E2EE`. The transport switch, token grants, removal from LiveKit and the one key per call are unit and integration tested in the server.
> - Not verified: real cameras and microphones, echo behaviour with speakers, more than three people, a peer-to-peer call of three or more (without LiveKit), a production LiveKit deployment, TURN relaying, real packet loss and mobile handoffs, automatic picture-in-picture on switching tabs, touch dragging, and browsers other than Chromium. These need the manual checklist in [TESTING.md](TESTING.md#calls).

## Using it

- **Join:** _Call_ in the header starts the room's call. While a call is running, the button shows how many people are in it (_Join · 2_), and the others see a "… started a call" notice with a _Join_ button.
- **Microphone and camera:** you join with the microphone and camera you last used. If one can't be used (no device, permission denied, in use by another app), you join without it and a notice says why.
- **Controls** (below the stage):
  - _Mute_ keeps the microphone open and sends silence, so unmuting is instant.
  - _Camera off_ releases the camera, so its light goes off; turning it on asks for it again.
  - The arrow menu switches microphone or camera and lets you choose [call quality](#call-quality-on-changing-networks). The browser remembers your choices.
  - _Reduce background noise_ (in the same menu, on by default) removes typing, fans, traffic and other sounds that aren't a voice from your microphone before the others hear it ([Background noise reduction](#background-noise-reduction)). The choice is remembered.
  - _Present_ (screen-sharing mode only, while nobody else shares): share a browser tab, a window or the entire screen, with or without audio. It becomes _Stop_ while you share. During a call the stage shows the people instead of the share picker.
  - _Layout_, _Picture-in-picture_ and _Full screen_: see [Layouts](#layouts).
  - _Leave call_.
- **Tiles:** a tile shows the camera (your own mirrored), or initials when the camera is off. It also shows a muted icon, a green ring while that person is speaking, and _Connecting_ / _Reconnecting_ / _Can’t connect_. Voices never depend on which tiles are shown.
- **Photos:** the camera button on someone's tile takes a full-resolution photo of them with their own camera, merged from a burst of frames and finished with a look on your computer ([Photos](#photos)).
- **People list:** a microphone icon marks who is in the call, crossed out when they are muted.
- **Headphones:** in a watch party the show's sound comes out of everyone's speakers. Browsers cancel the call's own audio from your microphone, but not necessarily a Netflix tab or a shared screen, which can then echo to the others. Headphones (or muting while you're not talking) avoid it.

## Enhance incoming cameras

Click **Enhance** next to the other person's name at the bottom of their large video. In any layout, open the arrow beside the camera button and select **Enhance incoming cameras**. Both controls change the same setting. It starts off and the browser remembers your choice on this device. It affects the cameras you receive. Your self-view, outgoing video and [screen share enhancement](WEBRTC.md#optional-video-enhancement) stay independent.

The webcam pipeline measures each camera's noise and brightness on the GPU, removes the noise (fully on noisy 720p cameras, lightly on small pictures) and brightens the picture only when it is dim. When the main camera needs enlargement, WebSR then upscales the cleaned picture 2×. Smaller tiles and the grid skip the upscaling to limit GPU load. Each video adjusts to measured rendering time. Hover over **Enhanced** to see the active mode.

**Original** means the browser is showing the incoming video without effects, for example if WebGPU is unavailable or cannot keep up. Toggle the setting off and on to retry. Picture-in-picture always uses the original camera video.

## Photos

Hover over someone's camera and click the camera button (_Take a photo of …_) to take a photo of them, as in FaceTime. Their browser takes the photo with its own camera and sends it straight back to you.

- **Full resolution:** the photo is made from the camera's own frames at the resolution it captures (the call asks for 1280 × 720), taken before video encoding. It has none of the call video's compression, and it keeps every pixel even when the network or _Data saver_ shrinks the video you receive. It is not mirrored, and it shows the same view as their video, nothing more of the room.
- **Less noise than a video frame:** their browser takes a burst of six frames (about a fifth of a second) and merges them into one, as phone cameras do in low light. Where the picture is still, noise falls by up to two and a half times. Frames are lined up first, so a face that moves merges too, and wherever a frame still doesn't match (a blink, a hand moving), it is left out, so nothing ghosts.
- **Looks:** your computer finishes the photo, as a phone camera does. _Enhanced_, shown first, cleans up the noise that is left, sharpens fine detail lightly, brightens dim pictures and adds some contrast and colour, but leaves skin tones alone. _Smooth skin_ also smooths skin, keeping eyes, hair and edges sharp. _Original_ is the photo as their camera took it. The looks are made on your GPU, from your copy, and need WebGPU; without it, there is only the original.
- **Only to you:** the photo travels over your peer-to-peer connection with them, encrypted like the call's media. It never passes through the Vibe server or LiveKit, and nobody else receives it.
- **They're told:** "Alice took a photo of you" appears on their call stage, in full screen and in the picture-in-picture window too.
- **Their choice:** _Let others take photos of you_, in the arrow menu beside the camera button, turns photos of you off. It is on by default, as in FaceTime, and remembered. The camera button disappears for the others while it is off, and while your camera is off.
- **Saving:** your photos appear in the top-left corner of the stage. Open one to see it big, choose its look, save it as a JPEG or discard it. Saving saves the look shown, in the corner too; any look but the first gets its name in the file name, as in "… (original).jpg". Photos are kept in memory only, also after the call ends, until you discard them or leave the room.

### How photos work

Each mesh connection carries a data channel, `vibe-snap`. The offering side opens it before its first offer, and the answering side accepts that channel only. Both sides then send `hello` with the protocol version and whether photos of them are allowed, and again whenever that changes. A client without photos never says hello, so nobody sees the button for it.

1. The taker sends `snap` with a random request id.
2. The subject's browser checks that photos are allowed. It answers one request at a time, and at most one every 0.75 s from the same person. It reads six consecutive frames of the camera track, the last within 0.4 s of the first, with `ImageCapture.grabFrame()`, which works while the page is hidden (say, with the call in picture-in-picture). Browsers without it play the track in a detached video element and take a frame each time it shows a new one (`requestVideoFrameCallback`), or a single frame. A worker merges the frames ([burst merge](#burst-merge)) and encodes the result as a JPEG (quality 0.92). If the merge fails, the browser sends one frame as it is.
3. It sends a `photo` header (size, width, height), then the bytes as 16 KiB binary messages (pausing while more than 1 MiB is buffered), then `end`. Otherwise it answers `decline` with a reason: `not-allowed`, `camera-off`, `busy` or `failed`.
4. The taker accepts only photos it asked for: at most 10 MiB and 8192 pixels a side, exactly the announced size, starting with a JPEG marker. It keeps them as `image/jpeg` whatever the header says. A request fails after 15 s without progress, or when the connection closes.
5. The taker's browser makes the [looks](#looks) from the photo on its GPU, about 25 ms (a few hundred the first time), and keeps the original too.

### Burst merge

`apps/web/lib/photo/burst.ts`, plain TypeScript on RGBA bytes in a worker: about 0.4 s for six 720p frames.

1. **Reference:** the sharpest frame (least motion blur, by the energy of its Laplacian), favouring the middle of the burst. The others are merged into it. A frame identical to it (cameras repeat frames) is dropped.
2. **Alignment:** block matching in 16 px tiles, coarse to fine over a three-level luma pyramid (±16 px at the coarsest level, then ±1 at each finer one). A tile moves only if the move beats staying put by a margin of several standard deviations of noise, measured at each level, so noise doesn't make tiles wander.
3. **Noise level:** for each frame, the median over the picture of the 3x3 mean squared colour difference from the reference, where tiles moved after moving them back. The median is what noise alone gives, even when a face fills the picture or the camera is held in the hand. The smallest among the frames is used.
4. **Merge:** each pixel takes a frame as it is or moved back, whichever matches the reference better over a 7x7 window, so still parts keep their exact match. A frame counts fully where its 3x3 difference stays within 2.5 times the noise level and fades out quickly above it. The weights are eroded, then blurred, by a pixel, so where a frame is left out, its edges fade instead of ending in hard patches.

### Looks

`apps/web/lib/photo/look.ts`, on the WebGPU device that also enhances incoming video:

- **Enhanced:** measures noise and brightness and denoises with non-local means, as [incoming cameras](#enhance-incoming-cameras) are (without a previous frame), keeping 30% of the grain so the photo doesn't look painted. Then an unsharp mask on luma, only above a threshold and less on skin; a brightness gain only for dim pictures (the same rule as for video); and, for everything but skin, a gentle S-curve for contrast that keeps black and white, and vibrance, which saturates muted colours more than strong ones. Contrast would darken darker skin most, and skin in shade, so apart from that gain, skin keeps the brightness and colour the camera saw, whatever its tone. So do things the colour of skin, such as brown hair or wood. `apps/web/e2e/photos.spec.ts` checks this: it photographs the ten tones of the Monk Skin Tone scale, lit and in shade, and fails if either look moves any of them by more than one level in 255.
- **Smooth skin:** the same, after an edge-preserving (bilateral) blur of skin. Skin is told apart by its hue and by how much colour it has for its brightness, which skin of every tone shares, and here also by its smoothness, which hair, eyes and eyebrows lack. A quarter of its texture stays, and its grain isn't brought back.

## Layouts

While you are in the call, the room's main area becomes the **call stage**. It arranges the people and the room's **content** (someone's shared screen, or the watch party panel in Netflix mode) the way FaceTime, Meet and Zoom do. Layout is a choice each person makes for their own screen: it changes nothing for the others, and the choices are remembered in the browser.

The stage has three parts: a **main area**, a **strip** of smaller tiles beside it, and a **floating tile** over the main area.

| Layout           | What is big                                                                                                                                                                               |
| ---------------- | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| _Auto_ (default) | Content when there is some, with the cameras in the strip. Otherwise, in a call of two, the other person fills the stage and you float in a corner (FaceTime). From three people: a grid. |
| _Spotlight_      | Content when there is some. Otherwise the last person who spoke.                                                                                                                          |
| _Grid_           | Nothing: everyone (and the content) in equal tiles, sized to fill the area.                                                                                                               |

- **Show anyone big:** click a tile in the strip or the grid. It stays big (pinned) until you click _Unpin_ or click what would be big anyway. A share that starts takes the stage from a pinned person, as in other call apps.
- **Swap (make your own camera big):** click the floating tile. In a call of two the other person then floats instead. Click again to swap back.
- **Spotlight speaker:** it follows the last person who spoke, never your own voice, and waits 1.5 s before moving on, so that two people talking at once don't make it flicker. Silence changes nothing.
- **Strip:** _Right_ (default), _Left_, _Top_, _Bottom_ or _Hidden_. Drag the divider between the main area and the strip (or focus it and use the arrow keys) to resize it; double-click resets it. Screens narrower than 768 px put a left or right strip below the main area.
- **Your video:**
  - _Floating_ (default): in a corner over the person shown big. Beside content and in the grid you are a tile like everyone else.
  - _With the others_: always a tile.
  - _Hidden_: you don't see yourself; the others still do.
- **Floating tile:** drag it anywhere and it snaps to the nearest corner; arrow keys move it too. Minimize it to a small label and click the label to bring it back.
- **Full screen** puts the **whole stage** in full screen, so the strip, the floating tile and the controls stay where they are. Use the button in the controls, the button on the big tile, a double-click on the big tile, or the shared screen's own full-screen button and `f` key. To show only one camera in full screen, make it big and hide the strip.
- **Picture-in-picture** opens the people (not the content) in a small window that stays on top of other tabs and apps, with mute, camera, back to the tab and leave. It is meant for Netflix mode, where the show plays in another tab. It uses Document Picture-in-Picture, so it is available in Chrome and Edge 116+ only. Where the browser offers it (Chrome's automatic picture-in-picture for video calls), switching to another tab during the call opens the window automatically.
- **Presenting during a call:** your share on the stage shows its preview filling the space, with _Settings_ (share audio, quality and viewers, in a dialog), _Change source_ and _Stop sharing_ above it.
- **Theater mode** (from the shared screen's controls) hides the room's header and the people panel; the stage and its controls stay.
- **Sound:** a shared screen's sound keeps playing at your volume while its viewer is not on the stage (a person is shown big, or the share is a grid tile).

The rules live in one pure function, `resolveCallLayout()` in `apps/web/lib/call-layout.ts`. It takes the call's members, whether there is content, the layout, the pin, your video setting and the last speaker, and returns what is big, what is in the strip and who floats. The components only draw the result.

## Topology

Without LiveKit, and in every call of two, a **full mesh**: each member keeps one `RTCPeerConnection` to every other member, sending their microphone and camera and receiving the other person's. A call holds at most **8 people** (`LIMITS.callMembersMax`). Each member's upload and encoding work grows with every other member, so the camera's bitrate and resolution go down as the call grows:

| Other members | Camera per connection     | Upload for camera (total) |
| ------------- | ------------------------- | ------------------------- |
| 1             | up to 720p · 30, 1.5 Mbps | 1.5 Mbps                  |
| 2             | up to 720p · 30, 1 Mbps   | 2 Mbps                    |
| 3–4           | up to 480p · 30, 600 kbps | 1.8–2.4 Mbps              |
| 5–7           | up to 360p · 24, 350 kbps | 1.75–2.45 Mbps            |

Voice adds about 32 kbps per connection (Opus, mono, with echo cancellation, noise suppression and automatic gain control, and RNNoise when _Reduce background noise_ is on). Voice has high network priority, so under congestion the picture degrades before the sound does.

With LiveKit configured, a call of three or more uses it instead ([below](#calls-of-three-or-more-livekit)), and the table applies only to calls of two.

Call connections are **separate from screen-sharing connections**. Two people in a call while one of them shares a screen have two connections between them: the call's (both ways) and the share's (presenter to viewer). Each keeps its own lifecycle, codec settings and recovery.

## Call quality on changing networks

Choose **Automatic**, **Data saver** or **Audio only** in the lobby or the microphone and camera menu. The browser remembers the selection. Automatic keeps the camera limits above on healthy links. Data saver caps both directions at 360p, with lower limits when necessary. Audio only releases the camera and requests no incoming camera video. Switching back leaves your camera off until you turn it on. Screen sharing is independent of this choice.

A network pause is temporary. The sender stops transmitting video on the affected link while the camera stays open for the local preview. The camera light can stay on. The stage shows a notice and video can return automatically. Turning the camera off explicitly always releases it.

### How the limits work

Each client samples WebRTC statistics once a second. Sending and receiving have separate histories per peer in a mesh. On LiveKit the upload is shared and each remote track has its own receive history. Diagnostics include loss, audio concealment, jitter, buffer delay, video freezes, actual media rates and the selected connection type when available. No raw reports or addresses are sent to other members. The `call:quality` event relays small numeric limits and a congestion level between members of the current call.

The mesh combines the call size, user mode, receiver tile size and network limits by taking the most restrictive cap. The browser can still encode below it, following its own bandwidth estimate. A low estimate alone never reduces quality. Neither does the browser reporting that bandwidth limits the encoder: Chromium reports that whenever the app's own ceiling is the limit. Loss counts as congestion only while round trips show queues building, at least 25 ms above the lowest round trip of the last 30 samples. Random loss on an otherwise fast link, such as a weak radio signal, leaves the ceiling alone because a smaller picture cannot reduce it. Without round-trip measurements, all loss counts. Late audio can trigger adaptation right away. An isolated slow camera or high round-trip time alone does not.

| Camera ceiling | Frames per second |     Maximum video rate |
| -------------- | ----------------: | ---------------------: |
| 720p           |                30 |             1,500 kbps |
| 540p           |                24 |               800 kbps |
| 360p           |                20 |               400 kbps |
| 240p           |                15 |               200 kbps |
| 180p           |                10 |               100 kbps |
| 144p           |                 6 |                60 kbps |
| 120p           |                 3 |                35 kbps |
| Paused         |                 0 | No camera transmission |

Sustained trouble lowers the ceiling after two or three samples. On a narrow link, below 500 kbps of estimated upload, the estimate sizes a congestion cut. Audio concealment of 20% or more immediately selects the smallest picture. Speech loss or concealment of 15% or more counts whether or not queues are building. Concealment excludes comfort noise during silence where the browser reports it. Received audio loss is measured over at least 25 packets, so during silence suppression a single lost packet cannot look like heavy loss. Even a very low bandwidth estimate alone cannot pause the camera. A network pause requires five consecutive samples with at least 20% audio loss or concealment. Two better samples restart the smallest picture. Each pause within a minute of the camera resuming doubles that wait, up to 64 samples.

Recovery advances one level after three clean samples on the lowest two tiers and four above them. Any remaining congestion holds the ceiling where it is. If the link cannot carry the larger picture and the ceiling drops again within ten samples, the wait before the next attempt at that picture doubles, up to 64 samples. This applies whichever limit lifted the ceiling: the sender and the receiver each judge every lift. Once a picture holds for ten samples, earlier failures at it are forgotten. Loss of 20% or more looks like an outage or a burst rather than a lift the link couldn't carry, so it does not lengthen the wait.

For compatibility with older clients, level 5 on the signaling channel still means paused. Optional `sendNetwork` and `receiveNetwork` fields describe the two smallest tiers or an emergency pause. Clients refresh those hints every three seconds. After eight seconds without a refresh the receiver falls back to a 180p limit. Explicit camera-off, Audio only and layout choices do not expire.

These thresholds are initial tuning values. They do not guarantee particular frame rates or audio quality. The mesh requests Opus in-band loss recovery and silence suppression, prioritizes voice, and can limit speech to 24 or 18 kbps on constrained links. Where supported, receivers can request a short extra playout buffer for late speech. On healthy links the browser manages the buffer and voice bitrate. Hardware codec preference is opportunistic when negotiating a constrained link. A quality change does not trigger codec renegotiation.

The stage and picture-in-picture window report the largest visible tile per person. A tile must stay hidden for 1.5 seconds before the next quality check can suspend its video. This lets the stage move tiles without immediately interrupting transmission. Voice playback stays mounted. LiveKit subscribers select from the layers the publisher offers (typically 180p, 360p and 720p) and disable video delivery for hidden tiles. Dynacast can then stop unused layers.

### Calls alongside a share

The presenter exchanges congestion levels with the call locally, or through the trusted extension bridge for tab capture. Under sustained pressure, the camera steps down and the affected share sender can temporarily lower its video and stereo audio limits. An individual viewer cannot change another viewer's requested quality. A congested LiveKit publisher can affect all of that presenter's share senders. The saved share preset, codec and lower user caps are preserved. The temporary limits expire after six seconds without an update. Netflix controls its own stream.

## Calls of three or more (LiveKit)

In a mesh, every member uploads and encodes their camera once per other member. From three people a **selective forwarding unit** (SFU) is more efficient: each member uploads once and the SFU forwards to everyone else. Vibe uses [LiveKit](https://livekit.io), either LiveKit Cloud or a self-hosted server, and only when it is configured (`LIVEKIT_URL`, `LIVEKIT_API_KEY`, `LIVEKIT_API_SECRET`; see [DEPLOYMENT.md](DEPLOYMENT.md#6-calls-of-three-or-more-livekit)). Without it every call stays a mesh, as before.

### When a call moves

The server decides, and announces it in the call state as `transport: "mesh" | "livekit"`:

- **To LiveKit** as soon as the call has **3 members** (`CALL_SFU_MIN_MEMBERS`).
- **Back to peer to peer** once it has had fewer than 3 for **15 s** (`CALL_SFU_RELEASE_DELAY_MS`), so that someone reloading or briefly dropping out does not make everyone switch twice. A call of two stays on LiveKit for those 15 s.
- A new call always starts peer to peer.

### Switching without a gap

Clients switch **make before break**, in both directions, one person at a time:

- **Mesh → LiveKit:** each member connects to LiveKit and publishes while their existing peer connections keep running. A person’s tile and voice switch to LiveKit after the local voice publication is ready and their expected live track arrives (or when they send nothing), and only then is the peer connection to that person closed. A member who joins a call already on LiveKit gets no peer connections at all.
- **LiveKit → mesh:** members open peer connections to each other (the usual [Connections](#connections) rules) while LiveKit keeps carrying the media. Each person switches back once their peer connection is connected and its expected media track is live, and LiveKit is left once everyone is.
- **What is shown** for each person follows `pickCallRoute()`: the transport the call is meant to use if that person's media is ready there, otherwise the other one if it is ready, otherwise the intended one (_Connecting_). Tiles carry `data-via="mesh" | "livekit"` and _Show diagnostics_ lists the route of every person.
- **If LiveKit cannot be reached,** the client retries every 3 s and shows a notice; people whose peer connections still work are still seen and heard. If the call has gone back to peer to peer in the meantime (the server answers `LIVEKIT_UNAVAILABLE`), it stops trying without a notice.

### Access

- A member asks for access with `call:livekit:token` and gets `{ url, token, e2eeKey }`. Only **web clients of call members** get it, and only while the call is on LiveKit.
- The token is a **2-minute** JWT signed by the Vibe server (HS256 with the API secret, the format LiveKit expects). It names the member (identity = participant id) and a LiveKit room made for this call only: `vibe-call-<call session id>`, never the Vibe room's id. It allows joining, publishing the camera and microphone only, and subscribing; no data messages, no metadata changes, no screen share. Reconnecting within LiveKit does not need a new token; joining again does, and the client asks for one each time.
- When a member **leaves the call, is removed from the room or loses their seat** after the grace period, the server removes them from the LiveKit room (`RoomService.RemoveParticipant`), so that their token's remaining minutes cannot keep them in the call.
- The API key and secret never leave the signaling server, are not logged, and are removed from the web app's environment in the Docker image.

### End-to-end encryption (optional)

An SFU ends WebRTC's transport encryption: the LiveKit server decrypts the media it forwards, so whoever runs it could see and hear the call. With **`LIVEKIT_E2EE=true`**, each call gets a random 256-bit key that is sent to members only with their access and never appears in room state or logs. Clients encrypt and decrypt every frame with it in a worker (insertable streams), so LiveKit forwards frames it cannot read. A new call gets a new key. It is off by default: it costs CPU on every member's device, and a browser without encoded transforms cannot join such a call (it gets a notice).

### Media

- Each member publishes their microphone and camera **once**. The camera is sent in simulcast (as captured, up to 720p, plus 360p and 180p layers), and with _dynacast_ LiveKit stops sending layers that nobody watches. Voice uses LiveKit's speech preset with DTX and redundant audio (RED).
- The SFU publishes **copies** of the call's tracks, so the mesh, the self view and mute keep working on the originals while both transports run. Mute, camera changes and a network pause go through LiveKit's own mute and track replacement, and do not republish. Viewers keep their subscription while the camera is paused.
- Speaking rings use the received audio level, as on the mesh.
- `livekit-client` (about 630 kB before compression) is downloaded only when a call first moves to LiveKit, and the E2EE worker only when the call is encrypted.

## Background noise reduction

The browser's own noise suppression (always on for voice) removes steady noise such as a fan's hum, but lets sudden sounds through: typing, a dog, dishes. _Reduce background noise_ adds RNNoise, a small neural network built for voice calls, between the microphone and the peer connections:

```
microphone (echo cancellation, browser noise suppression)
  → AudioContext at 48 kHz → RNNoise AudioWorklet (WebAssembly) → MediaStreamAudioDestination
  → the track the peers receive
```

- **Off the main thread.** The AudioWorklet runs on the audio rendering thread, so a busy page or a background tab does not affect it.
- **Fixed delay of about 25 ms** (13 ms of buffering plus RNNoise's own 10 ms frames). Receivers keep voice and camera in sync from RTP timestamps, which are stamped after this stage, so the voice arrives that much later than the picture. That is well under the roughly 125 ms at which late sound becomes noticeable, and the buffer has a fixed size, so the delay cannot grow during a call.
- **No renegotiation.** Turning it on or off, or switching microphones, only replaces the outgoing track (`replaceTrack`). While it runs, the reducer's output track stays the same and a device switch only reconnects its input. The call starts with the plain microphone and switches to the cleaned one as soon as RNNoise has loaded.
- **What stays on the captured track:** mute (`enabled`), the self view and the device id the menu reads. The speaking ring measures the cleaned track, so typing does not light it up.
- **If it cannot run** (no AudioWorklet or WebAssembly, the files missing, the CSP blocking WebAssembly, audio not allowed to start), the plain microphone is sent and the option turns itself off, with a notice if you had just turned it on. The worklet would otherwise output silence without reporting an error, so the binary is compiled once on the main thread first to surface that failure.
- **Never applied to shared screen audio**, which is sent untouched (music and films would suffer).
- **Files:** `@sapphi-red/web-noise-suppressor` (MIT) provides the worklet and the WebAssembly builds of RNNoise (BSD) with and without SIMD. `apps/web/scripts/copy-rnnoise.mjs` copies them to `public/rnnoise/` before `next dev` and `next build` (about 220 kB downloaded, only when a call starts with noise reduction on). The library's JavaScript is imported on first use, since it cannot load outside a browser. WebAssembly needs `'wasm-unsafe-eval'` in the CSP ([SECURITY.md](SECURITY.md#web-app)).

## Code map

| File                                           | Contents                                                                                                                                        |
| ---------------------------------------------- | ----------------------------------------------------------------------------------------------------------------------------------------------- |
| `packages/webrtc/src/call.ts`                  | `CallSession` (the mesh, the switch to and from LiveKit, `pickCallRoute()`), `captureCallMedia()`, voice and camera constraints, encoding tiers |
| `packages/webrtc/src/sfu.ts`                   | `SfuLink`: one member's LiveKit connection (publishes copies of the call's tracks, E2EE)                                                        |
| `apps/server/src/calls/livekit.ts`             | LiveKit access tokens, room names, per-call E2EE keys, `RemoveParticipant`                                                                      |
| `packages/webrtc/src/signaling.ts`             | `webrtc:*` signaling shared with screen sharing; ICE server cache                                                                               |
| `packages/webrtc/src/peer-session.ts`          | `PeerSession`: perfect negotiation; `beforeAnswer` and `opusStereo` are used by calls                                                           |
| `packages/webrtc/src/audio-level.ts`           | Microphone level meter (the local "speaking" ring)                                                                                              |
| `packages/webrtc/src/noise-reduction.ts`       | `NoiseReducer`: RNNoise in an AudioWorklet between the microphone and the peers                                                                 |
| `packages/webrtc/src/snap.ts`                  | Photos: the `vibe-snap` data channel protocol (`SnapLink`), `grabFrames()` and `capturePhoto()`                                                 |
| `apps/web/lib/photo/`                          | Photos: the burst merge (`burst.ts`, in `burst-worker.ts`, started by `capture.ts`) and the looks (`look.ts`)                                   |
| `apps/desktop/crates/vibe-photo/`              | Photos: the same burst merge for the desktop app; its half of `vibe-snap` is `vibe-media/src/call/snap.rs`                                      |
| `apps/desktop/crates/vibe-render/src/enhance/` | Enhanced cameras and shares in the desktop app: the shaders and rules of `apps/web/lib/video-enhancement/`, and the looks of photos             |
| `apps/web/stores/photo-store.ts`               | Photos taken in the call, until saved or discarded; who just took a photo of you                                                                |
| `apps/server/src/rooms/room-service.ts`        | `joinCall`, `leaveCall`, `updateCallMedia`, call grace period, call signaling rules, transport switch, `liveKitAccess`                          |
| `apps/web/services/call-service.ts`            | Web app glue: join, leave, mute, camera, devices, noise reduction; leaves a stale seat                                                          |
| `apps/web/scripts/copy-rnnoise.mjs`            | Copies RNNoise's worklet and WebAssembly files into `public/rnnoise/`                                                                           |
| `apps/web/lib/call-layout.ts`                  | Layout rules: what is big, in the strip or floating; grid size; spotlight speaker; corners                                                      |
| `apps/web/components/room/call/`               | The call stage: tiles, floating tile, strip and grid, controls, layout menu, pop-out window                                                     |
| `apps/web/services/call-popout-service.ts`     | Opens and closes the picture-in-picture window; automatic picture-in-picture                                                                    |
| `apps/web/components/room/call-audio.tsx`      | Plays every member's voice, independent of the tiles                                                                                            |

## State and events

The call is part of room state: `room.call = { sessionId, members[], startedAt, transport }`, with `transport` either `"mesh"` or `"livekit"` ([Calls of three or more](#calls-of-three-or-more-livekit)). Each member has `participantId`, `audio` (microphone on), `video` (camera on) and `joinedAt`. The call is independent of the viewing mode: switching modes, starting a share or ending one does not affect it.

| Event                | Direction       | Payload / result                                                                                             |
| -------------------- | --------------- | ------------------------------------------------------------------------------------------------------------ |
| `call:join`          | client → server | `{ audio, video }` → the call state. Starts the call if it is empty                                          |
| `call:leave`         | client → server | `{}`. The call ends (session id cleared) when its last member leaves                                         |
| `call:media:update`  | client → server | `{ audio, video }`: mute, unmute, camera on or off                                                           |
| `call:livekit:token` | client → server | `{}` → `{ url, token, e2eeKey }` while the call is on LiveKit; else `LIVEKIT_UNAVAILABLE` (or `NOT_IN_CALL`) |
| `call:state`         | server → room   | `{ call }`, plus the usual `room:state`                                                                      |
| `webrtc:*`           | both            | The screen-sharing signaling events, with the call's `sessionId` (see below)                                 |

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

1. When a member appears in the room state, the offering side creates a peer connection with two `sendrecv` transceivers, audio then video. They carry the microphone and camera, or no track when one is off. The camera's encoder limits are set before the first offer, which also carries the data channel for [photos](#how-photos-work).
2. The answering side receives the offer with a new connection id. It replaces any older connection and, before answering (`PeerSession`'s `beforeAnswer`), attaches its own microphone and camera to the offered transceivers. The answer therefore already sends in both directions. Unlike screen sharing, the answer does not ask for stereo, high-bitrate Opus.
3. Both sides trickle ICE candidates. Once connected, the camera's encoder limits for the current call size and the voice priority are applied.
4. Both media lines always exist. Mute, camera on/off and device switches only call `track.enabled` or `RTCRtpSender.replaceTrack()` and **never renegotiate**.
5. Outgoing tracks share one msid, so receivers keep voice and picture in sync.

### Recovery

- **ICE restart:** duplicate restart attempts within a second are coalesced. Coming back online can prompt a restart for a broken connection. After 4 s `disconnected`, or on `failed`, the offering side restarts ICE, or the answering side asks it to (at most 5 automatic restarts).
- **Answering side watchdog (every second):**
  - no offer after 3 s: it asks for a connection (`webrtc:restart` with the placeholder id `00000000`);
  - not connected after 10 s: it asks again;
  - if its connection is `failed` or `disconnected` at that point, it drops it first and asks for a fresh one.
- **Offering side:** it rebuilds a connection that is still not up after 15 s. Normally the answering side has asked first.
- **Signals before the join acknowledgement:** an offer can arrive between the server adding a member and the member's `call:join` acknowledgement. It is kept and handled once the join completes.

### Disconnects and reloads

- **Socket drops:** a member whose web client disconnects **keeps their seat for `CALL_RECONNECT_GRACE_SECONDS`** (default 20 s). The other members keep their peer connections, which often survive a short signaling outage. On reconnect the client sends `call:join` again to reclaim the seat. It retries temporary acknowledgement, rate limit or service failures with backoff up to five seconds. It then asks for fresh connections where its own did not survive. If the seat was already given up, it joins again; if the call is full by then, it leaves.
- **Reload or tab close:** the page sends `call:leave` when it goes away (`pagehide`). If that message is lost, the reloaded page sees its participant still in the call without a local call session, and leaves for it. Either way the others don't wait for the grace period, and nobody rejoins a call without clicking _Join_.
- **Leaving or being removed from the room** removes the call seat at once.

## Privacy

- The microphone and camera are requested **only when you click Join call** (or turn one on). The camera is released whenever it is off. The `Permissions-Policy` allows `camera` and `microphone` for the app's own origin only.
- As with screen sharing, peer-to-peer connections expose each member's IP address to the other members of the call ([SECURITY.md](SECURITY.md#network-address-exposure-important)). A TURN relay sees encrypted packets and connection metadata only.
- On LiveKit, members connect to the LiveKit server instead of to each other, so they no longer see each other's IP addresses, but **the LiveKit server (LiveKit Cloud, or whoever runs it) receives everyone's media and IP address**. It can see the media unless `LIVEKIT_E2EE` is on. It knows each member only by their random participant id and the call by its random session id, not their names or the Vibe room.
- Device choices are stored in the browser's `localStorage`. Browsers make device ids specific to each site.
- A [photo](#photos) goes only to the person who took it, peer to peer, and the person in it is told. Its frames are merged on the computer of the person in it, and its looks are made on the taker's: no server sees it. Everyone can turn photos of themselves off. As with a screenshot of the call, nothing stops the taker from keeping or sharing the photo.

## Limitations

- 8 people at most, on LiveKit too (`LIMITS.callMembersMax`). Without LiveKit, each member's upload and CPU grow with the call size.
- LiveKit is all or nothing per call: everyone switches together, and a call of three or more cannot stay peer to peer while LiveKit is configured. The switch takes a second or two, during which a person can briefly show _Connecting_ if neither transport is ready for them.
- No per-person volume, no moderation (mute others, remove from the call only), and no blur or background effects.
- Layouts are personal: nobody can spotlight someone for everyone.
- Photos need a peer-to-peer connection, so they are unavailable in calls on LiveKit, whose access tokens allow no data messages. A photo has the camera's capture resolution, not its sensor's: a higher-resolution still (`ImageCapture.takePhoto()`) can interrupt the call's video on some systems and can show more of the room than the video does.
- The picture-in-picture window needs Chrome or Edge 116+. It shows the people only; the shared screen has its own picture-in-picture button.
- Menus, dialogs and tooltips work in full screen, but notifications (toasts) are not shown until you leave it. In full screen the Escape key leaves full screen (browsers reserve it), so close menus by clicking outside them.
- Echo from speakers playing the show (see [Headphones](#using-it)).
- Speaking detection uses fixed thresholds: very quiet microphones may not light up the ring, and loud background noise can (less so with _Reduce background noise_ on).
- _Reduce background noise_ removes sounds that aren't a voice. Other voices nearby, a TV or the show from your speakers still come through.
- iOS and Firefox should work (standard APIs throughout) but have not been tested.
