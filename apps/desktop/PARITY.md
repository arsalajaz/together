# Bring Vibe Desktop up to web feature parity

Implementation brief for Claude Code • Baseline `78db725` • macOS and Windows

## How to use this brief

For a first pull request, give Claude this instruction.

> Read `apps/desktop/PARITY.md` in this checkout. Implement tasks 1–3, including tests, in order. Follow the engineering constraints and verification section. Work through implementation and verification without stopping after a plan. Report the changes, actual test results and remaining gaps.

For the entire project, replace “tasks 1–3” with “tasks 1–16 in separate, runnable milestones”. For one feature, specify its number and include only the prerequisites it needs. The recovery note at the end is a separate product decision.

## What changes for desktop users

| Task                     | Desktop today                                               | Web behavior to match                                                             |
| ------------------------ | ----------------------------------------------------------- | --------------------------------------------------------------------------------- |
| 1 · Mode switch          | Netflix hides the call and leaves the share shortcut active | Calls stay visible across modes. Authorized users can switch back                 |
| 2 · People               | Passive initials, limited handoff and stop controls         | See participants, ask anyone eligible to present, transfer host, remove           |
| 3 · Settings             | Name on entry and OS appearance                             | Rename, choose theme, lock room, change capacity and control playback permissions |
| 4 · Invitations and chat | Quick copy, preview, unread count                           | Show active call count, selectable invite, timestamps, Reply and Join actions     |
| 5 · Presenter            | Three presets, sound toggle, stop and handoff               | Preview, change source and tune quality live, see individual viewers              |
| 6 · Viewer               | Mute, retry and fullscreen                                  | Share-only volume, theater and shortcut help                                      |
| 7 · Connection           | Connecting and reconnecting status                          | Live quality grade, stream statistics and detailed diagnostics                    |
| 8 · Devices              | Lobby preview and on/off switches                           | Choose and change inputs, check mic level, control noise reduction                |
| 9 · Call stage           | Equal tiles or small tiles over content                     | Auto, Grid, Spotlight, pin, swap, move and resize                                 |
| 10 · Call quality        | Handles some incoming limits                                | Auto, Data saver, Audio only and two-way network adaptation                       |
| 11 · Multitasking        | One main window                                             | Pop out the share or the call                                                     |
| 12 · Groups              | Mesh code, no LiveKit call transport                        | Support group layouts and server-directed transport changes                       |
| 13 · Photos              | No photo workflow                                           | Permission-aware camera photos, looks, save and discard                           |
| 14 · Enhancement         | Standard video rendering                                    | Independent, local share and camera enhancements                                  |
| 15 · Netflix             | Explanation only                                            | Pair an extension, check readiness and synchronize playback                       |
| 16 · Tab sharing         | Window and display sources                                  | Select one browser tab with its own sound                                         |

## Evidence from running the apps

I created a local web room and joined it from the native macOS debug app. I also created a separate desktop-hosted room. I used synthetic camera and share sources.

- The web host could ask the desktop guest to share, transfer ownership and remove a participant. The desktop invitation notice appeared. After transfer, the browser named the new host first. Desktop kept join order and offered initials without an equivalent People menu, even as host.
- A desktop test picture reached the browser. Its details showed **1920 × 1080, 60 fps, H.264, direct**. The browser had volume, enhancement, picture-in-picture, theater and fullscreen controls. The native presenter showed status, viewer count, stop and handoff.
- With a native camera call active, switching to Netflix on web replaced the desktop tiles with an explanation. Call membership and controls remained active. Returning to screen mode on web restored the tiles. Desktop had no return action. In Netflix mode the Share button was disabled, yet **⌘⇧S opened the source sheet**. I stopped at the sheet. This demonstrated a UI bug, with no evidence that a stream was published.
- **6/6** browser ↔ Rust peer tests passed. **65/65** other selected web, layout, sync and extension tests passed across runs. Four WebGPU cases initially skipped and passed on rerun with full Chromium. The extension tests used the real built extension and a simulated player.
- The **18-step native walkthrough** passed at 720 × 560, including chat focus, sound, handoff, a simultaneous call and share, reconnect, and quitting mid-share. This exercises GPUI separately from the six browser tests that use a headless Rust peer.

Other gaps below come from comparing the implementation and its tests. Windows, physical devices, TURN, a live LiveKit deployment and real Netflix playback were outside this run.

**Keep what works.** Desktop already supports room creation, invitation paste/preview and copy, chat and unread counts, reconnection, window/display sharing, sound controls, limited presenter handoff, viewer mute/retry/fullscreen, a call lobby, mic/camera toggles and independent call/share teardown. The cross-client suite covered moving video and audio both ways, restart, late join, reconnect, concurrent calls and presenter swaps.

## Engineering constraints for Claude

1. Check current code before editing. Read `docs/DESKTOP.md`, `docs/DESKTOP-MVP.md`, D32 in `docs/DECISIONS.md` and the applicable repository instructions. Keep Rust, GPUI, wgpu, libwebrtc, Fastify and Socket.IO. Preserve unrelated changes. Use local test endpoints. Do not push, publish, deploy or change production configuration.
2. Match web behavior with native controls. Keep UI, capture, rendering and transport separate. Keep blocking work off GPUI, cancel stale operations after room, source or session changes and release every associated device on leave. Support keyboard navigation, focus restoration, accessible names, narrow windows and both themes.
3. Use `packages/shared/src/events.ts`, `packages/shared/src/schemas/`, `apps/web/services/room-service.ts` and `apps/server/src/rooms/room-service.ts` as the wire reference. Keep protocol v1 and the desktop's existing `client: "web"` role. Reuse `RoomClient::request`, handle failed acknowledgements and reconcile authoritative snapshots by revision. Keep origin checks, TLS and existing invitation semantics. Keep credentials, session links, chat, photos, raw SDP and ICE addresses out of logs.
4. Each task must work end to end. Include tests and an observable outcome. Keep partial features unavailable until supported, with clear recovery when needed. Do not mark a feature complete based on a button or signaling alone.

**Path key** — `web/` means `apps/web/components/room/`. Under `apps/desktop/crates/`, `ui/` means `vibe-desktop/src/`, `media/` means `vibe-media/src/`, `wire/` means `vibe-protocol/src/` and `client/` means `vibe-client/src/`. `rtc/` means `packages/webrtc/src/`.

## First milestone

### 1. Keep calls visible and make mode changes safe

**Start in** `ui/room/{draw,mod,share,call}.rs`. Compare `web/{mode-switch,room-dock}.tsx`.

- In `stage`, compose the unsupported-playback explanation alongside the call. Allow starting or joining a supported call in either mode. Keep the camera's actual state visible and the mic, camera and leave-call controls available.
- Centralize the decision to start a share. Apply it in the button, `toggle_sharing`, keyboard action, source choice and async completion. Outside screen mode dismiss pending pickers, release obsolete capture and ignore late callbacks. Stop must always work for an active share.
- Offer **Return to screen sharing** via `room:mode:change` with `{mode: "screen"}` for the host or when `hostOnlyControls` is false. Show guests why a control is unavailable. Add the Netflix direction with task 15. When changing away from a local live share, confirm first. Cancel preserves it. Confirm stops it before requesting the switch. A remote change must also clean up the share without ending the call.

**Pass when** a web participant switches modes mid-call, camera tiles and audio continue, ⌘⇧S or Ctrl+Shift+S cannot open a picker there, and an authorized desktop user can switch back. Test a delayed picker result and verify that returning never starts capture automatically.

### 2. Add People and host actions

**Start in** `ui/room/{draw,mod,share}.rs`, `ui/words.rs`, `wire/room.rs`, `client/room.rs`. Compare `web/{participant-list,people-panel,room-header}.tsx`.

- Open People from a labeled header control, including at narrow widths. Have it share the side panel with Chat. Show count/capacity, names, You, Host, connection state, mic state, presenter/invitation and extension status. Show playback readiness when available. Put the owner first in the title and show the lock.
- Give the owner **Make host** and **Remove** for other participants. Send `room:owner:transfer` or `participant:remove` with `{participantId}`. Clear invalid actions as roles and membership change. Preserve the existing host stop-share action.
- Generalize the existing handoff to **Ask to share** via `screen:presenter:change` with `{participantId}`. In screen mode target a connected other person who is not presenting. Anyone can ask when idle. During a live share only the host or presenter can hand over. Explain that this ends the current share. The recipient chooses whether and what to capture.
- While touching participant labels, fix `nothing_on` in `draw.rs`. It splits a UTF-8 name at byte 1. Preserve a person's spelling and handle generic group wording separately. This is a code-review finding.

**Pass when** web transfers ownership to desktop and desktop can transfer it back, stale actions disappear, removal cleans up media, and a third participant can be chosen by name. Exercise names like Éva and 李 in the idle room.

### 3. Implement Settings and saved preferences

**Start in** `ui/{app,theme,home}.rs`, `ui/room/`, `wire/room.rs`. Compare `web/settings-dialog.tsx` and `apps/web/stores/preferences-store.ts`.

- **You** — rename in-room via `participant:update` with `{displayName}`. Match shared trimming and 32-character validation, update Home after success and retain the previous name on error. Offer System, Light and Dark on Home and in the room. Follow OS changes only in System.
- **Room** — expose owner controls. Send `room:lock` with `{locked}` separately from `room:settings:update` with `{settings: patch}`. Patch only changed fields from `maxParticipants`, `hostOnlyControls`, `syncBuffering`, `autoSync`. Decode missing settings and top-level `participantLimit` in Rust. Offer sizes from 2 through the server limit, disabling sizes below current occupancy. Host-only playback controls govern mode and playback. Preserve the server's separate sharing rules.
- **Advanced** — wire in stream defaults and connection details as tasks 5 and 7 land. Use versioned, bounded, per-profile local preferences. Restore defaults on invalid data. Include later choices for volume, enhancement, devices, call mode, privacy and layout. Start with camera off. Saved choices never authorize capture by themselves. Keep room grants and user content out of this store.

**Pass when** both clients see a rename, a locked room blocks new entrants and permits valid resume, guest changes fail, ownership transfer refreshes the form and restarting restores only that profile's choices.

## Watching together

### 4. Improve invitations, chat and room notices

**Start in** `ui/home.rs` and `ui/room/{mod,chat,draw}.rs`. Compare `web/{invite-dialog,join-gate,chat-panel}.tsx` and `web/use-room-notifications.ts`.

- Keep quick copy. Add a selectable invitation link, copy feedback and system share where available. Warn when locked and link the host to Room settings. Show the existing `RoomPreview.in_call` count and refresh/retry actions for stale, locked or full previews.
- Display local timestamps and group consecutive messages from one sender less than two minutes apart. Preserve scroll position, drafts, unread counts and history deduplication. When Chat is closed, show one replaceable in-app message notice with **Reply**. Announce a new call with **Join** opening the lobby. Suppress your own events, history replay and expired actions. Never auto-join.

**Pass when** a guest can see that a call is active before joining, Reply focuses Chat without losing a draft, a reconnect does not repeat notices and the invitation flow offers a fallback for clipboard failure.

### 5. Give presenters full stream controls

**Start in** `ui/room/share.rs`, `ui/devices.rs`, `wire/quality.rs`, `media/{presenter,peer,codecs}.rs` and `vibe-capture`. Compare `apps/web/lib/quality-choices.ts`, `web/{quality-choice,quality-picker,presenter-view}.tsx` and `rtc/screen-share.ts`.

| Choice                  | Native today           | Web target                                             |
| ----------------------- | ---------------------- | ------------------------------------------------------ |
| Lower bandwidth         | Slow internet · 720p30 | Data saver · 720p30                                    |
| Default resolution      | Best · 1080p60         | Sharp · 1080p60                                        |
| Additional quick choice | Lighter · 1080p30      | Best · 1440p60                                         |
| Advanced                | Three visible choices  | Nine presets from 480p30 to 2160p60, including 1080p30 |

- Reuse Rust's nine presets. Offer balanced, motion and clarity priorities, a per-viewer bitrate cap, total upload estimate and Auto or supported H.264/VP8/VP9/AV1 preferences. Show **Custom** when appropriate. Describe targets separately from measured output.
- Allow editing before and during a share. Extend the existing sound update path to send `screen:quality:update` with `{sessionId, quality, audio}`. Reconfigure source resolution/frame rate **and** each peer's encoder. Renegotiate codec or tracks as needed. A settings-only update is insufficient. Preserve the session, apply settings to late joiners and recover from a failed update.
- Add an optional muted local preview, per-viewer status and **Change source**. Keep the old source on cancel or failure. After successful replacement release it and update any audio tracks. Require explicit consent if the audio scope broadens. Exclude the microphone and Vibe call output. The current quality event carries no source field. If remote source metadata must change, extend the shared schema, server and clients compatibly and test old clients.

**Pass when** a web viewer can measure a live downshift and recovery without rejoining, continues hearing one share track through a successful replacement, and sees uninterrupted video after cancellation. Check audio-off → audio-on, a late viewer and simultaneous calls.

### 6. Add share volume, theater and discoverable shortcuts

**Start in** `ui/room/{mod,draw}.rs`, `media/{viewer,sink}.rs`. Compare `web/stream-viewer.tsx`, `web/call/share-audio.tsx` and `web/shortcuts-dialog.tsx`.

- Extend binary mute to a saved 0–100% share gain. Mute restores the previous audible level on unmute. Apply gain once to incoming share audio, independently of voice and system volume. Preserve it through reconnects and layout changes.
- Add theater mode and a keyboard help sheet under More and **?**. When the video has focus support **F** or double-click for fullscreen, **M** for share mute and **T** for theater. Support Escape, keep existing platform shortcuts, respect open dialogs and ignore viewer hotkeys in text fields. Keep share pixels uncropped and controls reachable.

**Pass when** reducing film volume to zero leaves speech unchanged, resizing or fullscreen preserves aspect ratio and typing “fmt?” in chat performs no actions.

### 7. Surface connection quality and diagnostics

**Start in** `media/{stats,presenter,viewer,call}.rs`. Compare `web/{connection-indicator,diagnostics-panel,stream-viewer,presenter-view}.tsx` and `rtc/stats.ts`.

- Keep reconnect status. Add a compact quality indicator, viewer stats overlay, named per-viewer diagnostics for presenters and an optional details panel in People. Use the weakest relevant connection for the summary. Show share, call and, once available, playback sync separately.
- Reuse the existing stats APIs. Key samples by peer, session and direction. Compute bitrate and loss from interval deltas. Show available resolution, FPS, codec, dropped frames, jitter, RTT, direct/relay path and enhancement status. Handle missing counters and resets. Cancel polling on teardown. Offer a redacted copy with no participant names, identifiers, addresses or credentials.

**Pass when** a two-viewer test attributes different readings to the right people, a reconnect resets counters without spikes and the copied text passes a redaction test.

## Calls and multitasking

### 8. Add microphone and camera selection and noise controls

**Start in** `ui/room/call.rs`, `ui/devices.rs`, `media/{engine,call}.rs` and `vibe-capture`. Compare `web/call/{call-lobby,call-controls}.tsx`, `web/room-dock.tsx` and `rtc/noise-reduction.ts`.

- Add voice/video entry points into the lobby, a local mic level meter when enabled, mic and camera menus before and during calls, remembered device choices and hot-plug recovery. Keep preview local until Join. Cancel releases all preview resources. Switch devices without leaving the call or silently unmuting.
- Desktop already uses WebRTC audio processing. Add a user-controlled noise-reduction path comparable to web RNNoise, avoiding stacked suppression. Preserve echo control, fall back clearly when unsupported and never filter the shared film as voice.

**Pass when** a denied or unplugged device leaves usable call controls, a muted mic stays muted after replacement and the camera is released on cancel, camera off and leave. Use fake devices in automation and list physical checks separately.

### 9. Replace the fixed tile row with web call layouts

**Start in** `ui/room/draw.rs` around `faces` and `people`. Port the pure decisions in `apps/web/lib/call-layout.ts` and its tests in `apps/web/test/call-layout.test.ts`. Compare `web/call/`.

- **Auto** prioritizes content. Without content, show the remote person large and self floating for two people, a grid for three or more. Add **Grid**, **Spotlight** following the active remote speaker with the web delay, and manual pin/swap. Reuse existing speaking, mute and reconnect indicators.
- Support floating, tiled and hidden self-view, draggable corner placement, arrow-key movement, minimize and restore. Allow the strip on each side, resize, reset or hide. Offer camera fit/fill, fullscreen overlay controls and access to stream settings while presenting. Keep shares uncropped and audio independent of visible tiles.
- Save layout choices. Clear stale pins when a person or share disappears. Keep keyboard focus and pointer targets usable after resize.

**Pass when** the port matches web layout fixtures and the native walkthrough covers two users, three users, a live share, fullscreen, pin removal and a narrow window with Chat.

### 10. Complete call quality and network adaptation

**Start in** `media/{call,stats,presenter}.rs`, `wire/signaling.rs`. Compare `rtc/{call-quality,call-network,call}.ts`, `packages/shared/src/schemas/signaling.ts` and `apps/web/e2e/call-quality.spec.ts`.

- Native already handles incoming hints and group-size limits. Add **Automatic**, **Data saver** (360p ceiling in both directions) and **Audio only** (release camera and request no incoming video). Leave speech and shares running. Returning from Audio only must leave the camera off until chosen.
- Port per-peer measurement, degradation and recovery timing. Send compatible `call:quality` hints including visible tile demand and optional `sendNetwork` / `receiveNetwork` levels. Use the largest visible instance across windows. Reset stale hints. Protect speech under pressure, temporarily constrain a competing share when required and restore the user's targets on recovery.

**Pass when** measured camera dimensions and received frames change in mixed web/native calls, Audio only keeps speech, and deterministic loss/recovery fixtures match the web policy without permanently reducing a healthy share.

### 11. Add native picture-in-picture

**Start in** `ui/app.rs`, `ui/room/` and `vibe-render`. Compare `web/stream-viewer.tsx`, `web/call/call-popout.tsx` and `apps/web/services/call-popout-service.ts`.

Provide a small always-on-top share viewer and a people-only call window with mic, camera, return and leave-call actions. Reuse the active media session and frame feeds, maintain one audio output and synchronize controls. Closing the pop-out returns to the main view. End it when its media ends or the room closes. Prevent recapturing Vibe windows where the platform supports exclusion.

**Pass when** repeated pop-out/return cycles do not create an extra peer, duplicate sound, a black main stage or an orphaned window. Verify both platforms separately.

## Expanded scope beyond the original MVP

These projects need dedicated milestones. Build and verify the smaller two-person improvements independently.

### 12. Support group calls and LiveKit transitions

**Start in** `media/call.rs`, `ui/room/call.rs`, `wire/room.rs`. Compare `rtc/{call,sfu}.ts`, `docs/CALLS.md` and `apps/web/e2e/livekit.spec.ts`.

The native engine has multi-peer mesh code but explicitly declines or leaves a non-mesh call. Verify three-person mesh first. Follow the server's `call.transport` and session ID. With LiveKit configured, the server can move three or more members to LiveKit and switch back after a delay. Request `call:livekit:token` as a member. Reuse camera and mic state, respect required end-to-end encryption and retire old routes after the new route works, deduplicating audio. Handle failed transitions, removal, reconnect and late credentials. Keep the call maximum of eight separate from room capacity. Screen sharing stays independent.

**Pass when** two participants grow to three and return to two, with motion and speech verified for each participant, mute preserved and no duplicate playback. Test mesh-only, LiveKit and LiveKit with encryption. Report any unavailable setup explicitly.

### 13. Add in-call photos and consent

**Start in** `rtc/snap.ts`, `web/call/photos.tsx`, `apps/web/lib/{call-photos.ts,photo/}` and `apps/web/e2e/photos.spec.ts`.

- Implement the existing `vibe-snap` data channel and capability handshake on compatible mesh calls. Expose **Let others take photos of you** prominently and match the web preference and notices. Check current permission and camera state on the subject's device for every request. Hide capture when unsupported, disabled or camera-off. Tell the subject who took a photo.
- Use the subject's unmirrored camera frames before encoding. Match the six-frame burst within 400 ms, alignment, motion-aware merge and single-frame fallback. Follow protocol rate limits, timeouts, bounded dimensions, 10 MiB JPEG limit, 16 KiB chunks and backpressure. Handle declines and interrupted transfers.
- Keep an in-memory tray through call end, clear it on room exit and write only explicitly saved photos. Offer Original, Enhanced and Smooth skin locally with the web skin-tone fixtures and original fallback. No server uploads.

**Pass when** web and desktop can each take an allowed photo of the other, opt-out and camera-off are enforced, a canceled transfer leaves no file, and Save exports only the selected look.

### 14. Enhance received shares and cameras locally

**Start in** `vibe-render`, `apps/web/lib/video-enhancement/`, `apps/web/hooks/use-video-enhancement.ts` and `apps/web/e2e/video-enhancement.spec.ts`.

Add independent, initially off, remembered Enhance toggles for shares and incoming cameras. Match the separate web pipelines, including camera denoise/low-light correction and selective upscaling for enlarged video. Reuse compatible shaders and licensed model resources. Adapt to render cost and tile size. Show the active processing mode. Fall back immediately to original frames on unsupported hardware, overload or GPU loss. Leave self-view, outgoing media and audio unchanged.

**Pass when** toggling one stream leaves the other unchanged, processing follows a swapped or restarted camera, and losing the GPU effect leaves moving video. Measure frame time and memory on both targets.

### 15. Connect Netflix mode to the browser extension

**Start in** `web/{netflix-panel,room-dock}.tsx`, `apps/web/services/{extension-bridge,extension-service}.ts`, `apps/extension/`, `packages/shared/src/{extension-protocol.ts,playback/,sync/}` and `apps/web/e2e/extension.spec.ts`.

- Implement the mode switch from task 1 and a setup checklist. Each person watches in their own browser account. Keep login and protected playback in the browser. Desktop needs playback state and controls only.
- First prove secure, user-initiated pairing of the extension to the **same participant**. Desktop already occupies the web client role. Opening the normal web invite can create another participant or conflict with that role. Reuse the extension's separate client role and existing server contracts where possible. Document any required bridge changes. Restrict pairing to intended origins and participants, expire it and revoke on leave. Never place a session token in a URL or copy browser login data.
- Show extension connectivity, title, position from server time, readiness, buffering and drift per person. Support opening Netflix, play/pause, ±10 seconds, resync, host-only controls and the room's sync settings. Retain call and chat during setup and playback.

**Pass when** a two-seat room remains two people after pairing. Exercise late join, disconnect, re-pair, permission changes, synchronization and return to screen mode using the project's simulated player. Record any real-player check separately.

### 16. Share one browser tab with its own sound

**Start in** `web/share-picker.tsx`, `rtc/capture.ts`, `apps/extension/entrypoints/{background.ts,popup/App.tsx}`, `wire/room.rs` and `ui/room/mod.rs` around `follow_share`.

Desktop window capture can include other windows' audio from the same app. Add a distinct **Browser tab** option using an explicit browser picker or the paired extension's existing tab capture flow. With the extension path, reuse pairing from task 15 and require the user's tab selection in the browser. Respect `presenterClient` for signaling. When the local extension presents, show its real status and stop action without starting another presenter or viewing yourself. Keep native window/display options available without the companion.

**Pass when** a second tab playing a different test tone is inaudible remotely, the selected tab's picture and sound arrive, stopping from either side cleans up, and a missing companion gives clear setup instructions.

## Separate decision about recovery after relaunch

Web reload can restore a participant using browser session storage. Native already resumes a temporary network interruption in memory and intentionally leaves on normal close. Keep that behavior by default. If crash recovery is requested, store a short-lived grant only in the platform credential store, scoped to the configured origin and profile. Follow `apps/web/services/session-storage.ts` and `room:resume` ownership rules. Never displace an active participant, restart capture automatically or retain credentials after explicit leave, removal or expiry. Test crash recovery separately from ordinary reconnect.

## Verification for every milestone

Run affected Rust tests and `pnpm check:desktop`. Extend `apps/desktop/crates/vibe-desktop/examples/walkthrough.rs` for actual window interactions and `apps/web/e2e/desktop.spec.ts` plus the Rust peer for mixed-client contracts. Run the relevant web reference specs. Tests against a headless peer cannot prove which native controls a user can reach.

**Reproduce the comparison locally** from the repository root with dependencies installed per `docs/DESKTOP.md`. In separate terminals on macOS run the following commands, one per terminal.

```sh
(cd apps/server && SERVER_HOST=127.0.0.1 node --import tsx src/index.ts)
PUBLIC_WEB_URL=http://localhost:3000 PUBLIC_SOCKET_URL=http://localhost:3000 pnpm --filter @vibe/web dev --hostname 127.0.0.1
VIBE_WEB_URL=http://localhost:3000 VIBE_SERVER_URL=http://127.0.0.1:4000 pnpm dev:desktop --synthetic --profile DesktopTest
```

Open `http://localhost:3000`, create a room, paste the invite into desktop, switch the host and exercise both presentation directions. For more than two seats, use the local server's room configuration. To run Playwright with its own test signaling server, exit the manual room and desktop app, stop the first terminal and leave the web dev server running.

```sh
# On this Mac the Command Line Tools linker needs its matching SDK.
# Use a subshell so the override remains local to these checks.
(
  export PATH="$HOME/.cargo/bin:$PATH"
  export SDKROOT="$(xcode-select -p)/SDKs/MacOSX.sdk"
  cd apps/desktop || exit 1
  cargo build --locked -p vibe-media --example peer &&
  cargo run --locked -p vibe-desktop --features synthetic --example walkthrough -- --narrow
)
SERVER_HOST=127.0.0.1 E2E_WEB_PORT=3000 E2E_SERVER_PORT=4000 \
  VIBE_DESKTOP_PEER="$PWD/apps/desktop/target/debug/examples/peer" \
  pnpm --filter @vibe/web test:e2e e2e/desktop.spec.ts --workers=1
```

Repeat the walkthrough in normal and dark modes. Check desktop ↔ desktop with `pnpm dev:pair --synthetic` on free ports. Exercise guest and host, narrow and fullscreen windows, permission denial, picker cancellation, reconnect and leave. Verify that stopping the call leaves the share running and vice versa. Confirm real frame/audio delivery for media work and release on exit. Use the physical-device matrix in `docs/DESKTOP.md` for release checks.

At each milestone report changed files, demonstrated behavior, tests run and results, skipped environments and remaining work. Preserve an independently runnable app at every milestone.
