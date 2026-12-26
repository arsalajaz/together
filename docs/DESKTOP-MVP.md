# Vibe Desktop MVP

Implementation brief for Claude Code · Repository `/Users/arsalajaz/Desktop/teleparty`

## Build this experience

Implement a native Rust desktop client for **macOS and Windows** in the existing Vibe monorepo. Work through the milestones below, starting with a short plan and continuing into implementation and verification. Keep each milestone runnable. Preserve unrelated working tree changes and follow the repository's applicable instructions.

**The MVP is a two-person watch party.** Alice creates a room, copies its invitation link and sends it to Bob. Bob pastes it into Vibe and joins. Alice shares a window or display with sound, Bob watches in fullscreen, and they talk, use their cameras and chat. They can swap presenters, reconnect after a short network interruption and leave without capture continuing. Either person can also use the existing web client.

Start on Apple Silicon and target Windows x64 from the first build. Keep the design portable to Intel Macs. Report the architectures actually verified. There is no Linux desktop target. The existing Linux-hosted server stays.

### Scope boundaries

- Keep `apps/web`, `apps/server` and `apps/extension` working. Use the existing Fastify and Socket.IO service. Preserve the public invitation format. Add the client alongside the web app during migration.
- Exclude Netflix, extension integration, Chrome Native Messaging, browser-tab capture, mobile clients, recording, photos, neural upscaling, group calls and LiveKit SFU switching. Do not delete existing features or lower server-wide room limits. If a room enters an unsupported mode or call transport, stop affected media safely and explain the limitation.
- A signed public release, store submission, purchases, automatic updates and production deployment are separate tasks. Do not push, tag, publish, deploy, change production secrets or enroll in paid services.

## Read the current contracts first

Use code and tests as the authority when older product docs disagree. Inspect these paths relative to the repository root.

| Area | Starting points |
|---|---|
| Overall behavior | `docs/ARCHITECTURE.md`, `docs/WEBRTC.md`, `docs/CALLS.md`, `docs/TESTING.md` |
| Wire format | `packages/shared/src/{constants,events,quality}.ts`, `packages/shared/src/schemas/` |
| Connection lifecycle | `packages/socket-client/src/client.ts`, `apps/server/src/socket/gateway.ts`, `apps/server/src/rooms/room-service.ts`, `apps/server/src/middleware/origin.ts` |
| Media interoperability | `packages/webrtc/src/{signaling,peer-session,screen-share,call,codecs,sdp}.ts` |
| Product reference | `apps/web/components/room/`, `apps/web/services/`, `apps/web/lib/video-enhancement/`, `apps/web/e2e/`, `docs/DECISIONS.md` section D32 |
| Development and release | `package.json`, `turbo.json`, `.github/workflows/deploy.yml`, `infrastructure/docker/`, `docs/DEPLOYMENT.md`, `docs/CALL-LAB.md` |

## 1. Test official GPUI with wgpu on both platforms

Start with [Zed's official GPUI](https://github.com/zed-industries/gpui) for the interface and [wgpu](https://github.com/gfx-rs/wgpu) for video rendering. Use published upstream releases and include `Cargo.lock` in the proposed diff. Do not depend on a GPUI fork or maintain custom framework patches.

First check how the selected GPUI release can display wgpu output on macOS and Windows. [GPUI's surface API](https://docs.rs/gpui/0.3.0/src/gpui/elements/surface.rs.html) is platform-specific. Verify the public APIs available on each OS before assuming GPUI exposes a shared device, queue or texture. Keep the platform-specific presentation code behind a small interface.

Create a small Cargo workspace under `apps/desktop/`. Pin the Rust toolchain. Keep the UI, room state and protocol, WebRTC and capture, and GPU rendering separate. Start with a few crates or modules. Keep GPUI types out of the media engine. Use Tokio for asynchronous work, Serde for wire types and structured, redacted diagnostics. Keep the UI thread responsive.

Build a repeatable development scene with a moving 1080p60 source, two camera tiles, a clickable floating dock and an editable chat field. Verify that the controls draw over the video and remain interactive during resizing, fullscreen transitions and high-DPI changes. Test closing the window during playback. Feed I420 or NV12 planes to reusable textures and use WGSL for color conversion and scaling. Respect frame strides, aspect ratio, color range and orientation. Bound pending work and drop stale video frames. Keep audio independent. Prefer a GPU-only path from rendering to display. Document any frame copies and measure their cost.

Measure release builds with a ten-minute synthetic run where hardware is available. Report device, backend, display refresh, input and displayed FPS, missed frames, frame times, CPU and memory trend. Aim for under 1% missed frames at 60 Hz on a 60 FPS synthetic input with responsive controls and bounded memory. Treat this as a proposed target. Separate GPU performance from network losses and decoder performance.

If official GPUI cannot support the embedded video and overlays on either target, or the required frame copies cause performance problems, document the blocker and compare the same scene using [Iced's shader primitive](https://docs.rs/iced/latest/iced/widget/shader/trait.Primitive.html). Present the results for review before switching frameworks. Continue independent protocol and media work while the decision is pending. Avoid maintaining two full interfaces.

## 2. Connect to real rooms

- Use the existing Socket.IO protocol over WebSocket. Evaluate `rust_socketio` against the real server early. Verify the exact `/socket.io` path without a trailing slash through the Next.js proxy, handshake auth `{ "protocolVersion": 1 }` against the current constant, allowed Origin, acknowledgement callbacks, timeout handling and reconnect behavior. Keep production origin validation and TLS verification intact.
- Default local signaling to `http://localhost:4000` and invites to `http://localhost:3000/room/<roomId>`. Support explicit public URL configuration for self-hosting. Accept a valid 22-character base64url room ID or a room URL for the configured origin. Reject mismatched origins with guidance. Never send an existing session token to a host chosen by an invitation.
- Use the existing `client: "web"` role for create, join, resume and peer addressing. The server currently reserves call access for that role. Use distinct test participants. Avoid replacing a connected participant or creating duplicate identities during resume.
- Implement preview, create, join, copy invite, leave, participant presence, connection status, session refresh and resume. Honor server room revisions. Handle locked, full, expired, removed, active elsewhere, unsupported protocol and offline states. Keep tokens in memory for this MVP. Explicit leave clears session and device state.
- Implement `chat:history`, `chat:send` and `chat:message`. Merge history, acknowledgement and broadcast by message ID. Respect server limits. Keep chat in memory. Never log tokens, full invite links, raw SDP, ICE addresses or user content.

**Checkpoint** — A browser and a desktop client join the same real room, exchange messages, resume without duplicates and leave cleanly.

## 3. Ship real media in small steps

Start with native WebRTC peer connections. Evaluate the [Rust libwebrtc bindings](https://docs.rs/libwebrtc/latest/libwebrtc/peer_connection/struct.PeerConnection.html) from the LiveKit Rust SDK. Using these bindings does not require a LiveKit server. Prove SDP, ICE and device support on both targets. Do not build a second signaling service or proxy media through Fastify.

1. **Receive a browser share first.** Make the desktop client render moving video and play remote audio. Test joining before and after the share starts. Stop, restart and replace the presenter without reviving obsolete tracks.
2. **Present from desktop.** Let the user choose a window or display, opt into shared sound and stop at any time. Evaluate ScreenCaptureKit on macOS and Windows Graphics Capture with WASAPI loopback on Windows. State exactly what audio will be shared. Exclude Vibe's own call output from the share. If safe audio isolation is unavailable, explain the limitation and offer video-only sharing. Do not silently broadcast all system audio or substitute the microphone. Track any missing shared-audio path as a gap.
3. **Add the two-person call.** Show a pre-join preview and explicit mic and camera controls. Start camera off. Allow voice only, camera toggling, mute, remote playback and leaving the call while continuing to watch. Use WebRTC audio processing for echo control where supported. Handle device loss, permission denial, capture cancellation and OS-level stop. Release the camera when disabled and all capture resources on exit.
4. **Run both together.** Calls and shares have independent peer connections and session IDs. The presenter offers for a share. The lexicographically smaller participant ID offers for a call. Follow existing connection ID, candidate buffering, restart, end-of-candidates and stale-message handling. Use `webrtc:ice-servers` for STUN and TURN, including credential expiry. Honor `screen:start`, `screen:stop`, `call:join`, `call:media:update`, `call:leave` and authoritative state events. Reconcile after reconnect. Never auto-start new capture on a fresh join.

Use the existing quality presets and codec negotiation. Get 720p30 reliable first, then target the current 1080p60 default where supported. Make incoming audio audible exactly once. Verify remote motion and audio samples independently of successful signaling. Synthetic sources belong only in explicit development and test modes.

## 4. Make the experience feel like Vibe

Use the existing visual identity, room illustration where appropriate, system typography, light and dark themes, soft blue accent, large video stage and compact floating controls. Put joining and sharing ahead of diagnostics. Preserve chat input focus, keyboard navigation and visible mic, camera and sharing state. Show connecting, reconnecting, permission and recovery states in plain language. Keep Stop sharing easy to reach. Defer pop-out windows and advanced effects until the core flow works.

## 5. Development and delivery

Keep existing pnpm commands working. Add documented cross-platform entry points, with names below or equivalent. Use portable scripts, avoid shell-specific environment syntax and shut down child processes on exit.

| Proposed command | Expected behavior |
|---|---|
| `pnpm dev:desktop` | Run the native client against an existing local server |
| `pnpm dev:native` | Start the server, wait for readiness, then start the client |
| `pnpm dev:pair` | Start a local server and two isolated development profiles for Alice and Bob |
| `pnpm check:desktop` | Check formatting, Clippy and Rust tests with locked dependencies |
| `pnpm build:desktop` | Produce the optimized build for the host OS |
| `pnpm package:desktop` | Produce an internal macOS app bundle or Windows executable with its runtime dependencies |

Document prerequisites and permissions, including macOS usage descriptions. Keep generated targets and binaries out of Git and the Docker context. Keep credentials out of client builds. Use only local or dedicated test endpoints.

Add macOS and Windows CI for Rust checks, integration tests and development build artifacts. Include a manual workflow for internal packaging. The current CapRover workflow runs on every push to main and restarts in-memory rooms. Provide a narrowly scoped workflow change to exclude desktop-only paths from production deployment while retaining relevant server, web, shared dependency, Docker and manual triggers. Explain any root manifest changes that still trigger deployment. Do not run the production workflow. Keep the current Next.js proxy and server container intact.

## Definition of done

Provide automated tests for protocol serialization, acknowledgements, invite parsing, reconnect, chat deduplication, signaling races and resource cleanup. Use the actual server for integration tests. Run existing affected checks and the desktop checks. Include a reproducible manual test matrix for physical devices.

- [ ] Desktop to desktop and desktop to browser, both presentation directions. Include macOS to Windows when both machines are available.
- [ ] Verify moving frames, shared sound, two-way speech and camera video during the same session. Check for echoed call audio. Verify fullscreen, mute, camera off, presenter swap and leave.
- [ ] Exercise denied permissions, canceled sharing, short network loss and rejoin, remote disconnect, server restart with room loss, and TURN when configured.
- [ ] Launch internal builds on each target. Confirm capture stops on exit and the app runs without local developer secrets.
- [ ] Record rendering measurements and the framework decision. Distinguish native hardware results, synthetic tests, CI builds and untested combinations.

Finish with a changed-file summary, exact startup commands, test results by platform, known gaps and the next priority. Keep the work local for review. If a toolchain, permission or physical machine is unavailable, finish every independent part and identify the exact checks still pending. Never present a mock, a compile-only result or a successful room join as evidence of working media.
