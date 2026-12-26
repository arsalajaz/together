# Desktop app

A native Vibe for **macOS and Windows**, written in Rust, in [apps/desktop](../apps/desktop). Two people watch together: create or join a room, share a window or a screen with its sound, talk with or without cameras, chat, and swap who shares. It uses the same server, rooms and invitations as the web app, so either person can be in a browser.

Left out on purpose: Netflix, browser tabs as a source, recording, photos, and calls of three or more. When a room switches to one of those, the app stops the media concerned and says why.

## What is verified

|                                    | macOS, Apple silicon                                     | macOS, Intel | Windows x64                 |
| ---------------------------------- | -------------------------------------------------------- | ------------ | --------------------------- |
| Compiles                           | Yes                                                      | Never tried  | Type check only, from a Mac |
| Automated tests                    | Pass                                                     | Never run    | Never run                   |
| Runs with test pictures and tones  | Yes                                                      | Never run    | Never run                   |
| Real screen, camera and microphone | **Not yet**: needs permission from the person at the Mac | Never run    | Never run                   |

The CI workflows that cover Windows are written but have not run yet. The checks that are still open are in the [manual test matrix](#manual-test-matrix).

## Prerequisites

Both systems need what the rest of the repository needs (Node.js 22.12 or newer, pnpm 12, `pnpm install`) and [rustup](https://rustup.rs). Rustup installs the right compiler by itself: the version is pinned in [rust-toolchain.toml](../apps/desktop/rust-toolchain.toml).

- **macOS 14 or newer:** the Command Line Tools (`xcode-select --install`). Xcode is not needed.
- **Windows 10 version 2004 or newer, or 11:** the Visual Studio Build Tools with _Desktop development with C++_ and a Windows SDK.

The first build downloads the prebuilt WebRTC library and takes a few minutes. `apps/desktop/target` starts at about 5 GB and grows with every change, to tens of GB over time; delete it whenever you like.

## Commands

Run these from the root of the repository.

| Command                | What it does                                                                   |
| ---------------------- | ------------------------------------------------------------------------------ |
| `pnpm dev:desktop`     | Runs the app against a server that is already running                          |
| `pnpm dev:native`      | Starts a server, waits until it is ready, then runs the app                    |
| `pnpm dev:pair`        | Starts a server and the app twice, for Alice and Bob, side by side             |
| `pnpm check:desktop`   | Formatting, Clippy and all tests, with the versions in `Cargo.lock`            |
| `pnpm build:desktop`   | An optimized build for this computer                                           |
| `pnpm package:desktop` | `dist/Vibe.app` or `dist/Vibe/Vibe.exe`, and a `.zip` of it, in `apps/desktop` |

The `dev` commands use a server that is already on port 4000, or start their own and stop it when they end. They accept these options:

- `--synthetic` uses moving test pictures and tones instead of the screen, camera and microphone. Only development builds have it.
- `--release` runs an optimized build.
- `--join <link>` fills in an invitation.

The quickest look at everything, without any permission:

```bash
pnpm dev:pair --synthetic
```

To try the app together with a browser, run `pnpm dev` in one terminal and `pnpm dev:desktop` in another.

### Which Vibe it uses

| Variable          | Default                 | Meaning                                                                                                 |
| ----------------- | ----------------------- | ------------------------------------------------------------------------------------------------------- |
| `VIBE_WEB_URL`    | `http://localhost:3000` | The web app: the origin of invitations. All that a deployment needs                                     |
| `VIBE_SERVER_URL` | `http://localhost:4000` | The server, only if it has an address of its own. With only `VIBE_WEB_URL` set, the same as the web app |

To run the development build against a deployed Vibe, set the address that people open in their browser:

```bash
VIBE_WEB_URL=https://vibe.example pnpm dev:desktop
```

`VIBE_SERVER_URL` alone is not enough: the app would still say that it belongs to `http://localhost:3000`, and the server refuses that. Variables go on the command line: the app does not read `.env`. `pnpm dev:native` and `pnpm dev:pair` are for a local server only.

A package can have the address built in: `pnpm package:desktop --web-url https://vibe.example`. The address is fixed when the app starts. An invitation for another address is refused with an explanation, so a session token never goes to a host that an invitation chose. The server still checks the `Origin`, and `https` certificates are checked as usual.

### Keyboard

| Keys (⌘ on macOS, Ctrl on Windows) |                       |
| ---------------------------------- | --------------------- |
| ⌘D / ⌘E                            | Microphone / camera   |
| ⌘⇧S                                | Share or stop sharing |
| ⌘⇧C                                | Chat                  |
| ⌘⇧I                                | Copy the invitation   |
| F11 (macOS also ⌃⌘F), Esc          | Fullscreen, and back  |

## Permissions

**macOS** asks the first time something is used. The app never asks before you press the button that needs it.

- **Screen:** the app uses the system's own chooser for windows and screens (macOS 14). macOS may still ask for _Screen & System Audio Recording_.
- **Camera** and **Microphone:** the two sentences that macOS shows are in [Info.plist](../apps/desktop/packaging/Info.plist).
- With `pnpm dev:*`, macOS asks on behalf of the terminal or editor that started the app, not of Vibe.
- Packages have no Apple identity ("ad hoc" signature). macOS therefore treats each new build as a new app and can ask again. On another Mac, the first start needs _System Settings → Privacy & Security → Open Anyway_.

**Windows** has one switch each for the camera and the microphone, under _Settings → Privacy & security → … → Let desktop apps access_. Sharing needs no permission. SmartScreen warns about the unsigned `.exe`: _More info → Run anyway_.

If something is denied, the app says what no longer works and has a button to the right settings page.

### Which sound is shared

The share sheet says this before anything starts. Sound is a switch of its own there, and can be paused while sharing.

| Source         | Sound                                                                           |
| -------------- | ------------------------------------------------------------------------------- |
| A window       | Everything that app plays, from its other windows too. Nothing from other apps. |
| A whole screen | Everything the computer plays, notifications too, except Vibe itself.           |

Vibe's own output, which has the other person's voice in it, is always left out, and the microphone is never used in its place. Where Windows cannot separate the sound of one app (before version 2004), only the picture can be shared, and the sheet says so.

## How it is built

`apps/desktop` is a Cargo workspace of its own. pnpm, Turborepo and the server's Docker image ignore it.

| Crate           | Responsibility                                                                                      |
| --------------- | --------------------------------------------------------------------------------------------------- |
| `vibe-protocol` | Wire types, limits, error codes, quality presets and invitations. Counterpart of `packages/shared`  |
| `vibe-client`   | Socket.IO over WebSocket, acknowledgements, reconnecting and resuming, the room and the chat        |
| `vibe-media`    | Peer connections for the share and the call, signaling, recovery. Knows nothing about the interface |
| `vibe-capture`  | Screen, window, sound and camera of the system; test pictures and tones                             |
| `vibe-render`   | Turns I420 and NV12 frames into a picture with wgpu                                                 |
| `vibe-desktop`  | The app, with GPUI                                                                                  |
| `vibe-testkit`  | Starts the real server, and a TURN relay, for tests                                                 |

The rules of the web client apply here too ([WEBRTC.md](WEBRTC.md), [CALLS.md](CALLS.md)): the share and the call have separate connections and session ids, the presenter offers for a share, the smaller participant id offers for a call, and the server's state always wins. The app joins as `client: "web"`, because the server lets only that role into calls.

Session tokens and chat live in memory only. Leaving a room clears them and releases every device. Closing the window or quitting leaves the room first. Logs contain no tokens, invitations, SDP, network addresses, names or messages; the log of the WebRTC library is always off because it has addresses in it.

### Decisions

**GPUI for the interface, wgpu for the video.** Both are published releases (`gpui` 0.3.0, `wgpu` 31.0.1), without a fork or patches. GPUI has no public way to show a wgpu texture, so the two meet at one small interface, [`output`](../apps/desktop/crates/vibe-render/src/output/mod.rs):

- **macOS:** wgpu draws into an IOSurface that GPUI's `paint_surface` shows. The picture never leaves the GPU.
- **Windows:** GPUI 0.3 has no such function there. The finished picture is copied to memory, and GPUI uploads it again: two copies per frame at the size on screen, not at the size of the film.

**Iced was not measured, and the switch is not proposed.** The brief asks for that comparison if GPUI cannot show video with controls on top, or if the copies cost too much. On both paths the controls draw over the video and stay usable, and the copied path met the target on the Mac ([below](#rendering-measurements)). What a Mac cannot answer is how the copied path does on a Windows computer, and an Iced scene on a Mac would not answer it either. So this stays **open until the scene has run on Windows**. If it misses more than 1% of the frames there, build the same scene with Iced's shader primitive and compare them on that computer before going further.

**A small Socket.IO client instead of `rust_socketio`.** Version 0.6.0 was tried first against the real server ([spikes/socketio-eval](../apps/desktop/spikes/socketio-eval)). The path without a trailing slash, the Next.js proxy, `Origin` and acknowledgements work. Two things do not: a lost acknowledgement never times out, and a handshake that the server refuses, such as for an old protocol version, looks like a connection. Resuming a session depends on both. The replacement is one file, [`socket.rs`](../apps/desktop/crates/vibe-client/src/socket.rs), over `tokio-tungstenite`.

**`libwebrtc` from the LiveKit Rust SDK for media.** It is the same engine as Chrome's, with echo cancellation and hardware encoding, and needs no LiveKit server. The share has a peer connection factory of its own: within one factory, the engine sends the microphone on every sound track, and the film would have carried voices.

**H.264 first when sharing.** Macs and graphics cards encode it in hardware. 1080p at 60 frames is too much for most processors in VP9 or AV1. The other codecs stay in the offer.

## Rendering measurements

`cargo run --release --example scene` shows a moving 1080p60 film, two 720p30 camera tiles, a floating dock and a chat field in a real window, and prints what it measured. Nothing crosses a network and nothing is decoded, so these numbers are about drawing only.

Release build on 25 December 2026. MacBook Air, Apple M4, macOS 26, Metal, built-in display at 60 Hz with scale 2. Input: 60 frames per second.

| Run                      | Path                  | Displayed | Missed               | Between frames, p50 / p99 / max | Drawing the interface, p50 / p99 | CPU, of one core | Memory, start → end (peak) |
| ------------------------ | --------------------- | --------- | -------------------- | ------------------------------- | -------------------------------- | ---------------- | -------------------------- |
| 10.5 minutes, 1280 × 801 | On the GPU            | 60.0      | 0.003% (1 of 37,731) | 16.7 / 16.8 / 33.4 ms           | 0.6 / 0.9 ms                     | 45%              | 237 → 238 MB (244)         |
| 30 s, fullscreen         | On the GPU            | 60.0      | 0%                   | 16.7 / 16.8 / 16.9 ms           | 0.6 / 1.0 ms                     | 43%              | 270 → 269 MB (271)         |
| 60 s, 1280 × 801         | Copied, as on Windows | 60.0      | 0%                   | 16.7 / 18.2 / 18.7 ms           | 3.1 / 4.2 ms                     | 50%              | 266 → 269 MB (283)         |
| 30 s, fullscreen         | Copied, as on Windows | 60.0      | 0%                   | 16.7 / 18.1 / 18.4 ms           | 3.1 / 4.1 ms                     | 50%              | 322 → 322 MB (323)         |

The target was under 1% missed at 60 Hz with level memory. The Mac meets it on both paths. The copies cost about 2.5 ms per frame, 5% of a core and 30 to 50 MB. **None of this says how Windows does:** other graphics cards, drivers and memory, and a display above 60 Hz leaves less than 16.7 ms for each frame.

The processor time includes making the three test pictures. Turning a frame into a picture and waiting for the graphics card takes 4 to 4.5 ms, on a thread of its own.

To repeat it, from `apps/desktop`:

```bash
cargo run --release --example scene -- --seconds 600            # what the app does here
cargo run --release --example scene -- --seconds 60 --copied    # what Windows does, anywhere
cargo run --release --example scene -- --exercise               # macOS: clicks, types, resizes, fullscreen, closes
```

Keep the window visible: the system draws nothing for a covered one. The scene leaves that time out and reports it as `hidden_seconds`.

## Automated tests

`pnpm check:desktop` runs all of these. The tests start `apps/server` themselves, with production's rules for origins.

| Where                          | What                                                                                                                                                                                                                                                                                                                                                                                                |
| ------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `vibe-protocol`                | Serialization against the server's formats, invitations, limits, errors                                                                                                                                                                                                                                                                                                                             |
| `vibe-client`                  | Acknowledgements, timeouts, merging the chat; against the real server: join, chat, resume without duplicates, leave, full, locked, removed, replaced, a wrong protocol version, offline, restart of the server; a deployment behind `https`, and a certificate that is not trusted                                                                                                                  |
| `vibe-media`                   | Real encoding, network and decoding between two clients through the real server. The tests read frame numbers from the pixels and find tones in the samples, so a connection without media fails. Sharing, swapping, late joining, interruptions on both sides, calls, cameras, mute, sharing during a call without voices in the film, moving to a media server, and that every device is released |
| `vibe-media`, `relay.rs`       | Share and call with direct connections forbidden, through a TURN relay with the passwords that the server issues                                                                                                                                                                                                                                                                                    |
| `vibe-render`                  | Colours, orientation, strides and scaling, read back from the GPU                                                                                                                                                                                                                                                                                                                                   |
| `vibe-capture`, `vibe-desktop` | Pixel conversion, and the texts of the interface                                                                                                                                                                                                                                                                                                                                                    |

Two more need a window or a browser and are started by hand:

```bash
# The real interface, clicked through against a real server, with a friend in the same process.
cd apps/desktop
cargo run --features synthetic --example walkthrough -- [--dark] [--narrow] [--pictures <folder>]

# The desktop's engine against the web app in Chrome, in both directions.
cargo build --example peer
cd ../web
VIBE_DESKTOP_PEER=../desktop/target/debug/examples/peer pnpm exec playwright test e2e/desktop.spec.ts --project chromium
```

All of them use test pictures and tones. None of them proves that a real screen, camera or microphone works.

## Manual test matrix

Write down the date, both computers, both systems and the commit with each run. Use `pnpm dev:desktop` with `VIBE_WEB_URL` set to a test deployment, or packages made with `--web-url`. Two computers need an `https` address for the browser's side.

**Pairs**

|     | Alice       | Bob         | Result |
| --- | ----------- | ----------- | ------ |
| A   | macOS app   | macOS app   | Open   |
| B   | macOS app   | Browser     | Open   |
| C   | macOS app   | Windows app | Open   |
| D   | Windows app | Browser     | Open   |
| E   | Windows app | Windows app | Open   |

**For each pair**

| #   | Do                                                                                         | Expect                                                                                                                                                                                              |
| --- | ------------------------------------------------------------------------------------------ | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| 1   | Alice creates a room and copies the invitation. Bob pastes it and joins                    | Both see each other's name. No device is on: no camera light, no recording sign                                                                                                                     |
| 2   | Alice shares a window that plays a film, with sound                                        | Bob sees it move and hears it once, in step with the picture. Alice hears it once                                                                                                                   |
| 3   | Alice plays something in another app                                                       | Bob does not hear it                                                                                                                                                                                |
| 4   | Both join the call without headphones, film running                                        | Both hear each other. Nobody hears themselves, not in the call and not in the film                                                                                                                  |
| 5   | Alice shares a whole screen with sound while Bob talks                                     | Bob does not hear his own voice                                                                                                                                                                     |
| 6   | Turn cameras on and off, mute and unmute                                                   | The other side follows within a second. The camera light goes out when it is off                                                                                                                    |
| 7   | Bob goes fullscreen and back, resizes, and moves the window to a screen with another scale | Sharp picture, usable controls, focus stays in the chat while typing                                                                                                                                |
| 8   | Alice presses "Let Bob share", and Bob shares                                              | Bob chooses first; nothing starts by itself                                                                                                                                                         |
| 9   | Stop a share from the system's own menu, and by closing the shared window                  | The share ends on both sides, with a sentence that says why                                                                                                                                         |
| 10  | Cancel the system's chooser                                                                | Nothing happens, no error                                                                                                                                                                           |
| 11  | Turn Alice's Wi-Fi off for 5 seconds, then for 60                                          | After 5 seconds it goes on by itself. After 60 she is back in the room or told that it is over; nobody is there twice                                                                               |
| 12  | In a call with a film on, connect headphones, take them away, and unplug the camera in use | Within about 2 seconds, film and voices move to the new default device, and so does the microphone. Without any microphone left, a notice says so. A lost camera has a notice too; the call goes on |
| 13  | Restart the server while sharing                                                           | Both are told that the room is gone. Capture has stopped                                                                                                                                            |
| 14  | Quit while sharing and in a call                                                           | No camera light, no recording sign, no process left. The other side knows at once                                                                                                                   |
| 15  | Leave a film running for an hour                                                           | Memory and temperature stay level, sound and picture in step                                                                                                                                        |

**Once per system**

| #   | Do                                                                                       | Expect                                                              |
| --- | ---------------------------------------------------------------------------------------- | ------------------------------------------------------------------- |
| 16  | Deny the screen, the camera and the microphone, one at a time, then allow them again     | A sentence says what does not work. The button opens the right page |
| 17  | Start the package on a computer without development tools and without `VIBE_*` variables | It starts and uses the address it was packaged with                 |
| 18  | Join over two networks that need TURN, such as a phone's hotspot and an office           | It connects. `apps/server` has `TURN_URLS` set                      |
| 19  | Run the scene for ten minutes (see [Rendering measurements](#rendering-measurements))    | Under 1% missed frames at 60 Hz                                     |
| 20  | Watch on a display with 120 Hz or more, and on two with different scales                 | Even motion, sharp text                                             |

## CI, packaging and deployment

- [desktop.yml](../.github/workflows/desktop.yml) checks, tests and packages the app on macOS and Windows, for changes to the app, the server or `packages/shared`. The builds are kept for 7 days and use a local server. No secrets.
- [desktop-package.yml](../.github/workflows/desktop-package.yml) is started by hand with the address of a Vibe, and makes packages for internal use. It publishes nothing.
- [deploy.yml](../.github/workflows/deploy.yml) no longer runs for a push that changes **only** `apps/desktop/**`, this document, the [brief](DESKTOP-MVP.md) or the two workflows above. A deployment restarts the server and ends every room, and none of those files are in the image.

Everything else still deploys, also when desktop files change in the same push. That includes the root files that the app touches: `package.json` (its commands), `.dockerignore`, `.prettierignore`, and `apps/web/e2e`. **The push that adds the desktop app therefore deploys once.** They are not excluded because a change to them can change the image.

`.dockerignore` keeps `apps/desktop` out of the image. `target`, `dist` and packages are not in Git.

## Known gaps

**Never run**

- Anything on Windows. The code for capture, sound, cameras and the copied picture was only type-checked.
- A real screen, its sound, a real camera and a real microphone, on any system. So echo cancellation, hearing incoming sound exactly once, the isolation of the shared sound and changing headphones during a call are built but not proven.
- Two computers, a real TURN server, a display above 60 Hz, two displays, and Intel Macs.

**Missing**

- No choice of microphone, speaker or camera: the app uses the system's default, and follows it when it changes. No level meter before joining a call.
- Names and settings are forgotten when the app closes.
- On Windows, pixel conversion runs on the processor, the picture is copied through memory, and the `.exe` has no icon.
- If the connection drops between joining and the server's answer, the server keeps an extra seat until its reconnect grace period ends (5 minutes by default). In a room for two, that seat is the last one.
- No signature, notarization, installer, updates or third-party licence notices. A public release needs all of them, and an identifier other than `local.vibe.desktop`.
