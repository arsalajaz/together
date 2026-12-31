# Desktop app

A native Vibe for **macOS and Windows**, written in Rust, in [apps/desktop](../apps/desktop). People watch together: create or join a room, share a window or a screen with its sound, talk with or without cameras, chat, and swap who shares. It uses the same server, rooms and invitations as the web app, so anybody can be in a browser.

Netflix plays in Chrome, where people are signed in, and the app has the controls ([Watching Netflix](#watching-netflix)). A single browser tab can be shared with the Vibe extension for Chrome ([Sharing one browser tab](#sharing-one-browser-tab)). Recording is left out on purpose.

## What is verified

|                                    | macOS, Apple silicon                                     | macOS, Intel | Windows x64                 |
| ---------------------------------- | -------------------------------------------------------- | ------------ | --------------------------- |
| Compiles                           | Yes                                                      | Never tried  | Type check only, from a Mac |
| Automated tests                    | Pass                                                     | Never run    | Never run                   |
| Runs with test pictures and tones  | Yes                                                      | Never run    | Never run                   |
| Real screen, camera and microphone | **Not yet**: needs permission from the person at the Mac | Never run    | Never run                   |

The CI workflows that cover Windows are written but have not run yet. The checks that are still open are in the [manual test matrix](#manual-test-matrix).

## What it keeps

Choices such as the name, light or dark, and the quality of a share are saved on the computer, one file per profile (`--profile <name>`):

- macOS: `~/Library/Application Support/Vibe`
- Windows: `%APPDATA%\Vibe`

A file that is damaged, too large or from another version means the defaults; one wrong value does not affect the others. Rooms, sessions, messages and pictures are never in it. A saved choice also never starts anything: the microphone and the camera stay closed until somebody opens the look before a call, and sharing always begins with a choice of what to share. The code is in [preferences.rs](../apps/desktop/crates/vibe-desktop/src/preferences.rs).

A new version that is not installed yet waits in `~/Library/Caches/Vibe/updates` or `%LOCALAPPDATA%\Vibe\updates`.

## Installing and updating

**macOS:** open the `.dmg` file and drag Vibe to _Applications_. **Windows:** open the `-setup.exe` file. It installs for one person, without an administrator, into `%LOCALAPPDATA%\Programs\Vibe`, and Windows can remove it under _Installed apps_. What was chosen in the app stays.

A released app looks for a newer version when it starts and every six hours. It gets it only while the first screen is open, because in a room the connection belongs to the people in it. Entering a room interrupts that, and it goes on afterwards where it stopped. The new version is installed when somebody quits the app, or at once with **Restart to update**. Closing the window is not enough ([Closing the window](#closing-the-window)). Nothing ever closes the app by itself.

The first screen says which version this is and has **Check for updates**; on a Mac, so does the _Vibe_ menu. _Settings → Advanced → Keep Vibe up to date_ turns off everything that nobody asked for.

An app cannot replace itself when it runs from the disk image or a downloads folder, when it belongs to another account, or after three tries that changed nothing. Then it says so and has a button for the installer. Development builds and packages without `--update-url` never look for updates.

## Invitations and notices

**Invite** copies the link and shows it, with the system's own list of apps to send it with (macOS). The shortcut only copies. If the clipboard is busy, the link is there, selected, to copy by hand. A room that is locked or full says so before anybody sends a link that lets nobody in, and its host can go straight to the setting.

An invitation on the first screen says who is in the room, how many are in its call, and whether there is a place. After 15 seconds that counts as old: **Check again** asks anew, and so does coming back to the window.

While the chat is closed, the newest message appears for a moment with **Reply**. A call that somebody else begins appears with **Join**, which opens the look before the call and never joins by itself. Neither repeats what was there before joining or before a reconnect.

## Prerequisites

Both systems need what the rest of the repository needs (Node.js 22.12 or newer, pnpm 12, `pnpm install`) and [rustup](https://rustup.rs). Rustup installs the right compiler by itself: the version is pinned in [rust-toolchain.toml](../apps/desktop/rust-toolchain.toml).

- **macOS 14 or newer:** the Command Line Tools (`xcode-select --install`). Xcode is not needed.
- **Windows 10 version 2004 or newer, or 11:** the Visual Studio Build Tools with _Desktop development with C++_ and a Windows SDK.

The first build downloads the prebuilt WebRTC library and takes a few minutes. `apps/desktop/target` starts at about 5 GB and grows with every change, to tens of GB over time; delete it whenever you like.

## Commands

Run these from the root of the repository.

| Command                | What it does                                                                                                                                                                           |
| ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `pnpm dev:desktop`     | Runs the app against a server that is already running                                                                                                                                  |
| `pnpm dev:native`      | Starts a server, waits until it is ready, then runs the app                                                                                                                            |
| `pnpm dev:pair`        | Starts a server and the app twice, for Alice and Bob, side by side                                                                                                                     |
| `pnpm check:desktop`   | Formatting, Clippy and all tests, with the versions in `Cargo.lock`                                                                                                                    |
| `pnpm build:desktop`   | An optimized build for this computer                                                                                                                                                   |
| `pnpm package:desktop` | The app in `apps/desktop/dist`, as a `.zip` file and as an installer: `.dmg` on macOS, `-setup.exe` on Windows (needs [NSIS](https://nsis.sourceforge.io): `winget install NSIS.NSIS`) |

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
| ?                                  | All shortcuts         |

While the film has the keyboard, which a click on it does: **F** or a double click for fullscreen, **M** for its sound, **T** for theater. Text fields keep their letters.

### Closing the window

Closing the window does not end Vibe. It goes on in the background with everything as it is: the room, the call, a share, the chat, and the small windows on top. The microphone and the camera stay as they were, too.

|             | Open it again                                                                                 | Quit                                                      |
| ----------- | --------------------------------------------------------------------------------------------- | --------------------------------------------------------- |
| **macOS**   | Click Vibe in the Dock, or choose _Window → Show Vibe_                                        | ⌘Q, _Vibe → Quit Vibe_, or _Quit_ in the menu of the Dock |
| **Windows** | Click the icon near the clock (Windows may keep it behind the arrow there), or start it again | Ctrl+Q, or right-click the icon and choose _Quit Vibe_    |

Quitting during a call or a share opens the window and asks first. Only the Dock and logging out do not ask, because macOS then ends the app itself; the room still hears of it. When the window is closed in a room on Windows, a message near the clock says that Vibe goes on. If Windows has no place for the icon, closing the window quits as well, because nothing would lead back to it.

Starting Vibe on Windows while it runs opens the window that is there. With another `--profile`, or with `--join`, it starts a second one.

## Permissions

**macOS** asks the first time something is used. The app never asks before you press the button that needs it.

- **Screen:** the app uses the system's own chooser for windows and screens (macOS 14). macOS may still ask for _Screen & System Audio Recording_.
- **Camera** and **Microphone:** the two sentences that macOS shows are in [Info.plist](../apps/desktop/packaging/Info.plist).
- With `pnpm dev:*`, macOS asks on behalf of the terminal or editor that started the app, not of Vibe.
- Without a certificate, packages have an "ad hoc" signature. macOS then treats each new build as a new app and can ask again, **also after every update**. Any certificate prevents that, but only one from Apple avoids _System Settings → Privacy & Security → Open Anyway_ at the first start on another Mac ([Releasing](#releasing)). Updates do not need that step again.

**Windows** has one switch each for the camera and the microphone, under _Settings → Privacy & security → … → Let desktop apps access_. Sharing needs no permission. SmartScreen warns about the unsigned installer: _More info → Run anyway_. Updates that the app gets itself do not show that.

If something is denied, the app says what no longer works and has a button to the right settings page.

### While you share

The room shows a small preview, without its sound, and who is watching. For a whole screen the preview starts hidden, because Vibe's own window is on that screen too.

- **Sound & quality** has the web app's three choices (Data saver, Sharp, Best). **More options** has all nine sizes, what gives way first on a slow connection, a limit per viewer and the codec, with codecs that this computer cannot send left out. Changes reach everyone at once, over the connections they have: the capture, the encoders and, for another codec, one new offer. What the settings allow at most and what really arrives at each person are told apart. When a change does not work, the settings before it stay in force.
- **Change** offers another window or screen while the present one goes on. The new source takes over once its first picture is there. Closing the chooser, or a source that is gone, changes nothing for anybody. Going from one app's sound to that of the whole computer asks first.
- Sound that was left out can be switched on later. The same source is then captured again, with its sound.

The room is told what is shared now through `screen:quality:update`, which has an optional `source` for this. A server from before it ignores the field, and only the label that the others see stays the same.

### While you watch

- The film has a volume of its own, next to the voices and to the computer's. Turning its sound on again brings back the last level that could be heard. The level is kept for the next film and the next time.
- **Theater** leaves nothing but the film, its controls and, during a call, the call's. Anything that needs the rest, such as opening the chat or losing the connection, brings it back.
- **Connection details** shows size, frames, bitrate, losses, codec and path over the film.

### Before and during a call

**Start a call** and **Start a video call** open a look at oneself first, with what was on the last time. It shows the camera, a bar that follows the voice, and which microphone, speakers and camera are used. Only **Start call** or **Join call** lets the others see and hear it. Closing it releases both devices.

- The round button with the headphones has the same choices during a call. _Same as the system_ follows the system's own choice. The call goes on while something changes, and another camera takes over once it runs, so one that does not work changes nothing.
- A chosen device is remembered. While it is not connected, the system's is used. When a **microphone** comes or goes, the app takes the next one and says which. A microphone that is off stays off, whichever one it is. A **camera** that is unplugged turns the picture off, because another camera could show something that nobody should see.
- **Speakers** are where everything is heard: voices, and what others share. _Same as the system_ means the device that other programs play through. Windows can have a second default, only for calls, and WebRTC would take that one; if the two differ, a call seems silent although everybody's tile lights up. Speakers that do not open are replaced by the system's, and never by any others, and a sentence says so. Other programs can use the same ones meanwhile. On Windows, WebRTC cannot open speakers that are set to surround sound, or to a rate like 192 kHz; Vibe then plays through them by itself and lets Windows convert the sound, which still passes echo cancellation.
- A device that is not allowed, busy or missing keeps nobody out of the call, and its button works again as soon as it can be used.
- **Reduce background noise** filters out typing and fans with RNNoise, the same filter as in the web app. It is the last step after WebRTC's echo cancellation and volume control, and only for the microphone: the film never passes through it. WebRTC's own noise filter is off meanwhile, so that no voice is filtered twice. If the computer is too slow for it, or the microphone leaves out high sounds as many wireless headsets do, WebRTC's filter takes over and the switch says so.

### Who is where during a call

The rules are the web app's ([call-layout.ts](../apps/web/lib/call-layout.ts)), with the same test cases, so a call looks the same in both. The **Layout** button in the bar has the choices, and they are kept.

- **Auto** shows what the room watches large and the people beside it. Without anything to watch, the other person is large and one's own picture floats over them; three or more share the place equally. **Spotlight** follows whoever talks, but nobody before the last one has been large for a second and a half. **Grid** shows everything the same size.
- A click on a small tile makes it large and keeps it there, until **Unpin**, until that person or share is gone, or until something new is shared.
- **The small videos** can be on any side or hidden. Their size changes by dragging the line beside them, or with the arrow keys while it is focused. Two clicks on the line bring back the first size. In a window narrower than 768 pixels they are always in a row.
- **One's own video** floats, is with the others, or is hidden, which hides it from nobody else. The floating one goes to the corner it is dragged to, or that the arrow keys point to, and can be minimized.
- **Fill the space** crops the edges of cameras. A shared screen is never cropped. On a full screen, filled cameras go up to the edges, and the controls fade away until somebody moves.

Hiding or shrinking somebody changes nothing about what is heard.

### Small windows on top

The film and the call can each move to a small window that stays above other programs, with the buttons in the two bars. Moving one changes nothing for the connections or the sound: the same pictures are drawn somewhere else, and there is one volume, one microphone and one camera button, whichever window it is pressed in.

- **The film's window** has its sound and the way back, which appear while the mouse is over it. In the room, a note with **Show it here** takes the film's place.
- **The call's window** has only the people, with the microphone, the camera, the way back and **Leave call**. The people stay in the room as well.
- Closing a small window brings its picture back to the room. It closes by itself when the film, the call or the room ends. Leaving the call there leaves the room open.
- It comes back where it was and as large as it was, until the app closes.

While a whole screen is shared, all of Vibe's windows ask the system to leave them out of recordings, so that nobody sees the room inside the room. macOS 15 and newer may no longer honour that for every kind of recording; Windows does from version 2004. A window that is shared by itself never contains them.

### Photos

The round button with the camera on somebody's tile takes a photo of them, as in the web app ([CALLS.md](CALLS.md#photos)), and also between the two. Their own computer takes it, so it has every pixel of their camera, however small the video is at the moment.

- **Let others take photos of you** is with the microphone and the camera, before a call and during one. It is on at first, and kept. While it is off, or the camera is, the others have no button, and a request that comes all the same is refused. Whoever is photographed reads who did it, in the room and in the small window of the call.
- The photos lie at the left edge until they are saved or discarded, also after the call. They are only in memory, and gone with the room.
- A click shows one large, with the looks **Original**, **Enhanced** and **Smooth skin**. They are made here, on the graphics card, and leave the colour of skin alone. Without a real graphics card there is only the original.
- **Save photo** opens the system's own dialog and writes the look that is shown, and nothing else. The file appears once it is complete. Cancelling, or a folder that cannot be used, leaves no file.
- Photos need a direct connection. In a call that runs over a call server there is no button.

### Better pictures

The button with the sparkles makes what arrives look better, on this computer and for this person only, as in the web app ([shares](WEBRTC.md#optional-video-enhancement), [cameras](CALLS.md#enhance-incoming-cameras)). The film and the cameras have a choice each. Both are off at first, and kept. Nothing leaves the computer for it, and nobody else notices.

- **The film** gets clearer edges and calmer areas between them. The button is in the film's bar.
- **The others' cameras** lose their noise, and get more light where there is too little. The button is next to whoever is large, and the switch for every layout is with the microphone and the camera. One's own picture, and what one sends, stay as they are. A tile that is better has small sparkles beside the name.
- When the film or the large person is shown larger than it arrives, a small neural network (WebSR) doubles its size first. It begins without one, and tries the small, the medium and the large network for as long as each picture is ready in time.
- **Connection details** says what is done now. If a computer cannot do it, or not in time, or if the graphics card stops, the original goes on at once and the button says so. Turning it off and on tries again, and so do the next share and the next camera.
- The small windows on top show the original, and so does a share with more pixels than 3840 × 2160.

### Calls of three or more

Two people always talk directly. When somebody else joins and the server has a LiveKit server ([CALLS.md](CALLS.md#calls-of-three-or-more-livekit)), the whole call moves there, and back once it is small again. Without one, everybody connects to everybody. Up to eight people can be in a call, or fewer if the server says so.

- Everybody is seen and heard on the old way until the new one works, and never on both. A microphone or a camera that is off stays off while the call moves.
- With a call server, each person sends the camera once, in up to three sizes. The server passes on the size that each tile needs, and tells the senders which sizes nobody wants.
- If the call server cannot be reached, a note says so and the app keeps trying, with a new pass each time. The film, the chat and the room are not affected.
- When the server asks for **end-to-end encryption**, the app encrypts what it sends, and does not play or show anything that arrives without it.
- Shares never use the call server.

### How much of the connection a call uses

**Call quality** is with the microphone and the camera, before a call and during one, and is kept.

- **Automatic** starts with a full picture and adjusts it to the network.
- **Data saver** keeps every camera at 360 lines or less, in both directions.
- **Audio only** releases the camera and asks nobody for theirs. Voices and shared screens go on. Going back to another choice leaves the camera off until somebody turns it on.

Nobody sends more than is looked at: a small tile gets a small picture, and a tile that is hidden, or a window that is minimized or covered, gets none. (Windows does not say when other windows cover this one, so there only minimized windows and other virtual desktops count.)

When the network cannot carry everything, voices come first. The cameras get smaller, then stop, and a share gives way for as long as it lasts. A note over the call says so, and the dot at the top changes. Everything returns in steps once the network has been fine for a while, up to the quality that was chosen. The rules, times and messages between the computers are the web app's ([call-quality.ts](../packages/webrtc/src/call-quality.ts), [call-network.ts](../packages/webrtc/src/call-network.ts)), and [network.rs](../apps/desktop/crates/vibe-media/src/network.rs) has the same test cases.

### Watching Netflix

**Watch Netflix** is on the empty stage and under **More**, for the host or for everyone, as the room is set. It stops a share, after a question if that is one's own. Then the app shows what plays, where it is and who is ready. **Play**, **Pause**, ten seconds back or ahead and **Get in step** act on everyone's player, like those of the web app. If only the host decides, they say so.

The film itself stays in Chrome with the Vibe extension, on everyone's own account. The app never plays it, and never sees a sign-in, a cookie or a profile of the browser. To connect the extension:

1. **Show a code** in the app. It has eight letters and numbers, works once and for five minutes, and a newer one replaces it.
2. In Chrome, open Vibe's extension and type it under **In a room with the Vibe app?**
3. **Open Netflix** in the app, or open it in Chrome yourself.

The extension then acts as the same person, so a room for two stays a room for two. Either side can **Disconnect**, and leaving the room does so too. A short loss of the connection repairs itself. After Chrome was closed, a new code is needed. While the extension belongs to the app, web pages cannot use it ([D37](DECISIONS.md#d37-the-desktop-app-connects-the-extension-with-a-code)).

The extension has to be built for the same Vibe, and a production server has to list it in `ALLOWED_EXTENSION_ORIGINS` ([DEPLOYMENT.md](DEPLOYMENT.md#7-browser-extension)). What is known about the real player is in [NETFLIX_INTEGRATION.md](NETFLIX_INTEGRATION.md).

### Sharing one browser tab

A window of a browser takes the sound of all its tabs along. **A browser tab** in the share sheet does not: it sends one tab, with only that tab's sound. The Vibe extension captures it, because only the browser can tell its tabs apart.

- Without the extension, the sheet says how to get it and shows the code that connects it, the same one as [for Netflix](#watching-netflix). Windows and screens can be shared without it, as always.
- With it, the person goes to the tab and chooses **Share this tab** under the extension's button. Nothing is shared before that click in the browser, and the choice about the sound is there too.
- The app then says that a tab is shared, whether with sound, and whether the browser is still connected. It never opens a second share beside it and does not play the tab back to the person who shares it. The tab stays audible in the browser.
- **Stop sharing** works on both sides. The share also ends when the extension is disconnected, when the room switches to Netflix, and when the person leaves, with a question before the last two.
- One person shares one thing. What the app shares has to stop before a tab can start.

Protected films stay black in a shared tab.

### How the connection is

The dot at the top shows the weakest connection in use: the film, the share to each viewer, the call, or the way to the server when nothing else is on. Words appear only when something is wrong. _Settings → Advanced → Show connection details_ adds the numbers to the people panel. **Copy** there makes a text to send to whoever helps, which has no names, ids or addresses in it. Every connection is measured once a second, by itself, so a new one starts from nothing.

### Which sound is shared

The share sheet says this before anything starts. Sound is a switch of its own there, and can be paused while sharing.

| Source         | Sound                                                                           |
| -------------- | ------------------------------------------------------------------------------- |
| A window       | Everything that app plays, from its other windows too. Nothing from other apps. |
| A whole screen | Everything the computer plays, notifications too, except Vibe itself.           |
| A browser tab  | Only what that tab plays. The other tabs are not heard.                         |

Vibe's own output, which has the other person's voice in it, is always left out, and the microphone is never used in its place. Where Windows cannot separate the sound of one app (before version 2004), only the picture can be shared, and the sheet says so.

## How it is built

`apps/desktop` is a Cargo workspace of its own. pnpm, Turborepo and the server's Docker image ignore it.

| Crate           | Responsibility                                                                                      |
| --------------- | --------------------------------------------------------------------------------------------------- |
| `vibe-protocol` | Wire types, limits, error codes, quality presets and invitations. Counterpart of `packages/shared`  |
| `vibe-client`   | Socket.IO over WebSocket, acknowledgements, reconnecting and resuming, the room and the chat        |
| `vibe-media`    | Peer connections for the share and the call, signaling, recovery. Knows nothing about the interface |
| `vibe-capture`  | Screen, window, sound and camera of the system; test pictures and tones                             |
| `vibe-render`   | Turns I420 and NV12 frames into a picture with wgpu, makes moving pictures and photos better        |
| `vibe-photo`    | A photo from the frames of a camera: merging a burst, JPEG in and out                               |
| `vibe-update`   | Newer versions of the app: finding, checking and installing them                                    |
| `vibe-desktop`  | The app, with GPUI                                                                                  |
| `vibe-testkit`  | Starts the real server, and a TURN relay, for tests                                                 |

The rules of the web client apply here too ([WEBRTC.md](WEBRTC.md), [CALLS.md](CALLS.md)): the share and the call have separate connections and session ids, the presenter offers for a share, the smaller participant id offers for a call, and the server's state always wins. The app joins as `client: "web"`, because the server lets only that role into calls.

Session tokens and chat live in memory only. Leaving a room clears them and releases every device. Quitting leaves the room first; closing the window does not. Logs contain no tokens, invitations, SDP, network addresses, names or messages; the log of the WebRTC library is always off because it has addresses in it.

### Decisions

**GPUI for the interface, wgpu for the video.** Both are published releases (`gpui` 0.3.0, `wgpu` 31.0.1), without a fork or patches. GPUI has no public way to show a wgpu texture, so the two meet at one small interface, [`output`](../apps/desktop/crates/vibe-render/src/output/mod.rs):

- **macOS:** wgpu draws into an IOSurface that GPUI's `paint_surface` shows. The picture never leaves the GPU.
- **Windows:** GPUI 0.3 has no such function there. The finished picture is copied to memory, and GPUI uploads it again: two copies per frame at the size on screen, not at the size of the film.

**Iced was not measured, and the switch is not proposed.** The brief asks for that comparison if GPUI cannot show video with controls on top, or if the copies cost too much. On both paths the controls draw over the video and stay usable, and the copied path met the target on the Mac ([below](#rendering-measurements)). What a Mac cannot answer is how the copied path does on a Windows computer, and an Iced scene on a Mac would not answer it either. So this stays **open until the scene has run on Windows**. If it misses more than 1% of the frames there, build the same scene with Iced's shader primitive and compare them on that computer before going further.

**A small Socket.IO client instead of `rust_socketio`.** Version 0.6.0 was tried first against the real server ([spikes/socketio-eval](../apps/desktop/spikes/socketio-eval)). The path without a trailing slash, the Next.js proxy, `Origin` and acknowledgements work. Two things do not: a lost acknowledgement never times out, and a handshake that the server refuses, such as for an old protocol version, looks like a connection. Resuming a session depends on both. The replacement is one file, [`socket.rs`](../apps/desktop/crates/vibe-client/src/socket.rs), over `tokio-tungstenite`.

**`libwebrtc` from the LiveKit Rust SDK for media.** It is the same engine as Chrome's, with echo cancellation and hardware encoding, and needs no LiveKit server. The share has a peer connection factory of its own: within one factory, the engine sends the microphone on every sound track, and the film would have carried voices.

**A changed copy of that binding.** WebRTC can play each received track at its own volume before it mixes them, but the binding does not offer it. The copy in [vendor](../apps/desktop/vendor) does, and the [README](../apps/desktop/vendor/README.md) there lists every difference. Playing the film outside WebRTC would have needed no copy, but would also have taken the film out of what the echo cancellation knows, so that others would hear it through the microphone.

The same copy lets the microphone pass through a noise filter of our own after WebRTC's processing, which is where the web app has it too. The filter is [`nnnoiseless`](https://crates.io/crates/nnnoiseless), RNNoise in Rust. It gave the same samples as the web app's WebAssembly for the same input, once its volume was corrected ([voice.rs](../apps/desktop/crates/vibe-media/src/voice.rs)).

**A share without sound still has a sound line.** The engine crashes when a track is taken off a sender, so a source without sound gets a track that nothing feeds.

**Messages that arrive before anybody listens.** The binding reports a data channel and starts to deliver its messages at the same time, so the other side's first word about photos could get lost. The copy keeps early messages until somebody asks for them.

**The web app's own shaders.** The looks of photos and better moving pictures use the programs of the web app ([common, measure, denoise, tone, look, share and present](../apps/desktop/crates/vibe-render/src/enhance)), copied as they are, the same burst merge written in Rust, and the same rules for how much a computer is asked to do ([quality.rs](../apps/desktop/crates/vibe-render/src/enhance/quality.rs)). The tests have the web app's cases, with the ten tones of the Monk scale.

**The networks run without a browser.** WebSR is a library for browsers, so [network.rs](../apps/desktop/crates/vibe-render/src/enhance/network.rs) builds the same three networks for wgpu from the same files of weights ([models](../apps/desktop/crates/vibe-render/models), MIT). Layers that read the same input share one pass. A test enlarges a picture with each network and compares it with what the library made of it in Chrome: they are at most 2 of 255 apart, except for a few pixels at the edges.

**A second thread and a second graphics device for better pictures.** What a computer cannot do in time, or what takes a graphics device down, must not hold up any video. So one thread draws every video as it came, and another one, with a device of its own that is open only while it is needed, those that are made better. If it is late, stuck or gone, the first one goes on with the newest frame.

**The SDK's own client for call servers.** For calls of three or more the app uses `livekit`, the SDK that the `libwebrtc` binding belongs to, instead of a second implementation of its protocol. It normally makes an engine of its own, with its own microphone. Another small change in the [vendor](../apps/desktop/vendor/README.md) folder lets it use the engine that the app already has, so there is one microphone, one echo cancellation and one noise filter, whichever way a call goes. The rest of the app does not notice the difference: [`call/`](../apps/desktop/crates/vibe-media/src/call) gives the same members, pictures and measurements for both.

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

### What better pictures cost

From `apps/desktop`, `cargo run --release -p vibe-render --example measure` draws each kind of video at its own pace and says how long a picture takes, from the frame to the finished picture. The same Mac, on 26 December 2026; half of the pictures took no longer than the first number, and one in twenty longer than the second. The memory is that of the graphics card for this one video, all buffers included.

| Video                    | On screen   | As it came           | Filters             | Small network       | Medium              | Large               |
| ------------------------ | ----------- | -------------------- | ------------------- | ------------------- | ------------------- | ------------------- |
| Small camera, 320 × 180  | 480 × 270   | 1.4 / 1.6 ms, 2 MB   | 3.0 / 4.3, 3 MB     | –                   | –                   | –                   |
| Camera, 640 × 360 at 30  | 1920 × 1080 | 1.7 / 2.0 ms, 2 MB   | 6.8 / 11.3, 8 MB    | 7.7 / 12.6, 21 MB   | 9.7 / 16.4, 33 MB   | 19.7 / 24.4, 46 MB  |
| Camera, 1280 × 720 at 30 | 2560 × 1440 | 2.6 / 2.9 ms, 5 MB   | 20.1 / 23.5, 27 MB  | 21.7 / 24.0, 79 MB  | 20.9 / 22.9, 122 MB | 49.9 / 60.0, 172 MB |
| Share, 1280 × 720 at 30  | 2560 × 1440 | 2.6 / 2.9 ms, 5 MB   | 3.2 / 3.6, 21 MB    | 7.6 / 13.5, 104 MB  | 21.3 / 25.1, 147 MB | 24.6 / 25.6, 198 MB |
| Share, 1920 × 1080 at 60 | 2880 × 1620 | 4.0 / 4.3 ms, 11 MB  | 4.2 / 5.8, 43 MB    | 16.1 / 17.0, 219 MB | 17.1 / 18.9, 315 MB | 70.8 / 88.2, 427 MB |
| Share, 3840 × 2160 at 30 | 2880 × 1620 | 9.5 / 12.0 ms, 28 MB | 13.2 / 18.6, 157 MB | –                   | –                   | –                   |

A picture has 33 ms at 30 per second and 16.7 ms at 60, so this Mac keeps the large network for a camera of 640 × 360 and only the filters for a share of 1080p60. The times do not grow evenly because the system lowers the clock of the graphics card while there is little to do. **Nobody has measured this on Windows yet.**

## Automated tests

`pnpm check:desktop` runs all of these. The tests start `apps/server` themselves, with production's rules for origins.

| Where                          | What                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| ------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `vibe-protocol`                | Serialization against the server's formats, invitations, limits, errors                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `vibe-client`                  | Acknowledgements, timeouts, merging the chat; against the real server: join, chat, the round trip, resume without duplicates, leave, full, locked, removed, replaced, settings and who the host is, a wrong protocol version, offline, restart of the server; an extension that joins with a code, what it plays, and both ways to end it; a deployment behind `https`, and a certificate that is not trusted                                                                                                                                                                                                                                                          |
| `vibe-media`                   | Real encoding, network and decoding between two clients through the real server. The tests read frame numbers from the pixels and find tones in the samples, so a connection without media fails. Sharing, swapping, late joining, quality and codecs while somebody watches, replacing the source, a source that fails, interruptions on both sides, calls, cameras, mute, sharing during a call without voices in the film, a silent film beside voices that stay as they are, measurements of the right person, and that every device is released. Microphones that come, go and refuse; noise and a voice through the real processing, with and without the filter |
| `vibe-media`, `quality.rs`     | What each call quality really sends, a picture that nobody sees, and a bad network: voices go on, cameras and share give way, and everything comes back                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| `vibe-media`, `relay.rs`       | Share and call with direct connections forbidden, through a TURN relay with the passwords that the server issues                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                       |
| `vibe-media`, `group.rs`       | Three people and up to eight, directly and over a real LiveKit server, plain and encrypted: there and back without hearing anybody twice, mute and cameras on the way, a call server that is away or stops, somebody who comes, goes or is removed, sound that is not encrypted although it should be                                                                                                                                                                                                                                                                                                                                                                  |
| `vibe-media`, `photos.rs`      | A photo in the camera's full size while the video is small, nobody who does not want it, and a camera or a call that ends meanwhile                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                    |
| `vibe-photo`                   | Merging frames that moved, noise, and files that are no photo                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                          |
| `vibe-render`                  | Colours, orientation, strides and scaling, read back from the GPU; a video that moves to another window without a gap; the looks of photos on skin and on other colours; moving pictures with less noise, more light and clearer edges, one of them without the other, with another camera, and as they came at once when the graphics device is lost, slow or stuck; the networks against those of the web app                                                                                                                                                                                                                                                        |
| `vibe-capture`, `vibe-desktop` | Pixel conversion, the texts of the interface, saved choices, who is where in a call, and that a report of the connection names nobody                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |

`vibe-update` has tests with a web server and signed releases of its own: lists that somebody else signed, changed or made up, files that are not the ones in the list, a download that breaks off, a second Vibe at the same time, and why an app cannot be replaced. On a Mac, a real app bundle takes the place of an older one, and one that does not start is never installed. On Windows, CI installs the real installer, updates it while an older version runs, and removes it ([try-installer.mjs](../apps/desktop/scripts/try-installer.mjs)).

The tests with a call server need [`livekit-server`](https://github.com/livekit/livekit) on the `PATH` (`brew install livekit`), and start it themselves. Without it they say that they were skipped. Set `VIBE_NEEDS_LIVEKIT=1` to make that a failure.

Two more need a window or a browser and are started by hand:

```bash
# The real interface, clicked through against a real server, with friends in the same process.
# One chapter takes up to 40 seconds. Several can run at the same time: each has its own server.
cd apps/desktop
cargo run --features synthetic --example walkthrough -- [--dark] [--narrow] [--call-server] [--pictures <folder>] [--only <chapter>] [--fullscreen]

# The desktop's engine against the web app in Chrome, in both directions.
cargo build --example peer
cd ../web
VIBE_DESKTOP_PEER=../desktop/target/debug/examples/peer pnpm exec playwright test e2e/desktop
```

`e2e/desktop-extension.spec.ts` connects the real extension to the desktop's engine, plays a simulated Netflix page in two browsers, and shares one of two tabs with different tones to a browser and a second desktop engine. The click on the button in Chrome's toolbar is the one step that Playwright cannot do, so the tests allow the capture with a switch of Chrome instead. The walkthrough has a stand-in for the extension that speaks to the server like it, and never opens a browser.

`--call-server` runs the walkthrough with a LiveKit server. `e2e/desktop-group.spec.ts` has two browsers and the desktop's engine in one call. It takes the direct way, or that of a LiveKit server if `LIVEKIT_URL`, `LIVEKIT_API_KEY` and `LIVEKIT_API_SECRET` are set (and `LIVEKIT_E2EE=true` for encryption), like `e2e/livekit.spec.ts` ([TESTING.md](TESTING.md)).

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

| #   | Do                                                                                                                                                     | Expect                                                                                                                                                                                                             |
| --- | ------------------------------------------------------------------------------------------------------------------------------------------------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ |
| 1   | Alice creates a room and copies the invitation. Bob pastes it and joins                                                                                | Both see each other's name. No device is on: no camera light, no recording sign                                                                                                                                    |
| 2   | Alice shares a window that plays a film, with sound                                                                                                    | Bob sees it move and hears it once, in step with the picture. Alice hears it once                                                                                                                                  |
| 3   | Alice plays something in another app                                                                                                                   | Bob does not hear it                                                                                                                                                                                               |
| 4   | Both join the call without headphones, film running                                                                                                    | Both hear each other. Nobody hears themselves, not in the call and not in the film                                                                                                                                 |
| 5   | Alice shares a whole screen with sound while Bob talks                                                                                                 | Bob does not hear his own voice                                                                                                                                                                                    |
| 6   | Turn cameras on and off, mute and unmute                                                                                                               | The other side follows within a second. The camera light goes out when it is off                                                                                                                                   |
| 7   | Bob goes fullscreen and back, with a film and with cameras only, resizes, and moves the window to a screen with another scale                          | Sharp picture, usable controls, focus stays in the chat while typing                                                                                                                                               |
| 8   | Alice presses "Let Bob share", and Bob shares                                                                                                          | Bob chooses first; nothing starts by itself                                                                                                                                                                        |
| 9   | Stop a share from the system's own menu, and by closing the shared window                                                                              | The share ends on both sides, with a sentence that says why                                                                                                                                                        |
| 10  | Cancel the system's chooser                                                                                                                            | Nothing happens, no error                                                                                                                                                                                          |
| 11  | Turn Alice's Wi-Fi off for 5 seconds, then for 60                                                                                                      | After 5 seconds it goes on by itself. After 60 she is back in the room or told that it is over; nobody is there twice                                                                                              |
| 12  | In a call with a film on, connect headphones, take them away, and unplug the camera in use                                                             | Within about 2 seconds, film and voices move to the new default device, and so does the microphone, with a notice. Without any microphone left, a notice says so. A lost camera has a notice too; the call goes on |
| 12a | Turn the microphone off, then change it with a USB, a wired and a Bluetooth headset                                                                    | Bob hears nothing until it is turned on again, and then the new one                                                                                                                                                |
| 12b | Choose another microphone and camera before a call, during it, and after starting the app again                                                        | The bar and the picture follow at once. The choice is still there                                                                                                                                                  |
| 12c | Type and run a fan next to the microphone, with and without **Reduce background noise**                                                                | Bob hears the difference, and the voice stays clear. With a Bluetooth headset, the switch says when it cannot help                                                                                                 |
| 12d | Let another program use the camera or the microphone alone (Windows)                                                                                   | A sentence says that it did not start. It works after that program is closed                                                                                                                                       |
| 12e | Move the film and the call to small windows and back a few times, over another program and over one that fills the screen                              | They stay on top. The film is heard once, never stops and is never black. Bob notices nothing                                                                                                                      |
| 12f | Share a whole screen with both small windows open                                                                                                      | Bob sees the screen without any window of Vibe. If he does see them, write down the version of the system                                                                                                          |
| 12g | A third and a fourth person join the call, one of them in a browser, with a LiveKit server and without one                                             | Nobody disappears or is heard twice while the call moves. After they leave, two people are connected directly again                                                                                                |
| 12h | Stop the LiveKit server during a call of three, and start it again                                                                                     | A note says that it is away; the call comes back by itself. The film goes on                                                                                                                                       |
| 12i | Take photos of each other in good and in poor light, with every look, and save one                                                                     | Both read who took it. No ghosts of a hand that moved; the skin has the colour of the original. Only the look that was shown is in the folder                                                                      |
| 12j | Turn better pictures on for a film with dark scenes, subtitles and fast motion, and for a camera in a dim room                                         | Both are clearer, nothing smears or flickers, and sound and picture stay in step. **Connection details** says what is done. Moving the film to a small window shows the original                                   |
| 12k | Switch to Netflix, connect the extension with a code in Chrome, and play a real title on two accounts                                                  | Two people, not three or four. Play, pause and skip from the app reach both players. After **Disconnect** and after leaving, the player is left alone                                                              |
| 12l | Connect the extension, play something in two tabs, and share one of them with its button in the toolbar. Then stop, once in the app and once in Chrome | Bob sees that tab and hears only that one, also when another is in front. Alice still hears hers. Chrome's sign for a captured tab goes out                                                                        |
| 12m | Choose other speakers before a call, during it with a film on, and after starting the app again                                                        | Film and voices move there within a second, and Bob notices nothing. The choice is still there                                                                                                                     |
| 12n | Make one device the default and another the default for calls (Windows: Sound, Playback)                                                               | With _Same as the system_, voices come out of the first one, like everything else                                                                                                                                  |
| 12o | Windows: set the speakers to 5.1 or 7.1 (Sound, Playback, Configure), then to 192 kHz (Properties, Advanced), once before and once during a call       | No sentence about speakers. Voices and film are heard within a few seconds, at the right speed, and Bob hears no echo of himself                                                                                   |
| 13  | Restart the server while sharing                                                                                                                       | Both are told that the room is gone. Capture has stopped                                                                                                                                                           |
| 13b | Close the window during a call and a share, use another app for a few minutes, and open Vibe again from the Dock or the icon near the clock            | Bob notices nothing. Everything is as it was. On Windows, a message says that Vibe goes on                                                                                                                         |
| 13c | With the window closed: quit from the menu, from the icon near the clock, and from the Dock                                                            | The first two open the window and ask. After each, Bob sees at once that Alice is gone                                                                                                                             |
| 13d | Windows: start Vibe again while it runs, and end `explorer.exe` and start it again                                                                     | The window comes to the front, and there is one icon. After Explorer, the icon is back                                                                                                                             |
| 14  | Quit while sharing and in a call                                                                                                                       | No camera light, no recording sign, no process left. The other side knows at once                                                                                                                                  |
| 15  | Leave a film running for an hour                                                                                                                       | Memory and temperature stay level, sound and picture in step                                                                                                                                                       |

**Once per system**

| #   | Do                                                                                         | Expect                                                              |
| --- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------- |
| 16  | Deny the screen, the camera and the microphone, one at a time, then allow them again       | A sentence says what does not work. The button opens the right page |
| 17  | Start the package on a computer without development tools and without `VIBE_*` variables   | It starts and uses the address it was packaged with                 |
| 18  | Join over two networks that need TURN, such as a phone's hotspot and an office             | It connects. `apps/server` has `TURN_URLS` set                      |
| 19  | Run the scene for ten minutes (see [Rendering measurements](#rendering-measurements))      | Under 1% missed frames at 60 Hz                                     |
| 20  | Watch on a display with 120 Hz or more, and on two with different scales                   | Even motion, sharp text                                             |
| 21  | Install from the `.dmg` or `-setup.exe` file, on a computer that never had Vibe            | It opens after the system's warning, and is where other apps are    |
| 22  | With an older version installed: publish a newer one, open Vibe, press _Restart to update_ | The new version opens. Name, look and other choices are still there |
| 23  | The same, but quit the app instead, and open it again a minute later                       | The new version opens                                               |
| 24  | Allow the camera, the microphone and the screen, then update (macOS)                       | With a certificate, macOS does not ask again                        |

## CI, packaging and deployment

- [desktop.yml](../.github/workflows/desktop.yml) checks, tests and packages the app on macOS and Windows, for changes to the app, the server or `packages/shared`. The builds are kept for 7 days and use a local server. No secrets.
- [desktop-package.yml](../.github/workflows/desktop-package.yml) is started by hand with the address of a Vibe, and makes packages for internal use. It publishes nothing, and these packages never update themselves.
- [desktop-release.yml](../.github/workflows/desktop-release.yml) runs for a tag like `desktop-v0.2.0` and drafts a release ([Releasing](#releasing)).
- [deploy.yml](../.github/workflows/deploy.yml) no longer runs for a push that changes **only** `apps/desktop/**`, this document, the [brief](DESKTOP-MVP.md) or the three workflows above. A deployment restarts the server and ends every room, and none of those files are in the image.

Everything else still deploys, also when desktop files change in the same push. That includes the root files that the app touches: `package.json` (its commands), `.dockerignore`, `.prettierignore`, and `apps/web/e2e`. **The push that adds the desktop app therefore deploys once.** They are not excluded because a change to them can change the image.

`.dockerignore` keeps `apps/desktop` out of the image. `target`, `dist` and packages are not in Git.

## Releasing

The apps look for updates in the **latest published release** of this repository on GitHub, without an account. So the repository has to be public, and nothing else may be released from it. Another web server works too: `pnpm package:desktop --update-url` takes the address of any folder that has the files and `latest.json`.

**Once**

1. Make the key that signs updates, in a safe place outside of the repository:

   ```bash
   node apps/desktop/scripts/release.mjs new-key ~/vibe-update-key.pem
   ```

   Commit `apps/desktop/packaging/update-key.pub`. **Keep a copy of the private key.** Installed apps trust only this one: without it, everybody has to install the next version by hand, and whoever else has it can put any program on their computers.

2. On GitHub, under _Settings → Secrets and variables → Actions_:

   | Name                                                          | Kind     | Value                                                                                   |
   | ------------------------------------------------------------- | -------- | --------------------------------------------------------------------------------------- |
   | `VIBE_WEB_URL`                                                | Variable | The address of your Vibe, like `https://vibe.example`                                   |
   | `VIBE_UPDATE_PRIVATE_KEY`                                     | Secret   | The text of the private key                                                             |
   | `VIBE_MACOS_CERTIFICATE`, `VIBE_MACOS_CERTIFICATE_PASSWORD`   | Secret   | Optional: a certificate for code signing with its key, as a `.p12` file in Base64       |
   | `VIBE_NOTARY_KEY`, `VIBE_NOTARY_KEY_ID`, `VIBE_NOTARY_ISSUER` | Secret   | Optional: an App Store Connect API key (the text of the `.p8` file, its id, the issuer) |

   | Certificate for macOS                                                     | Permissions after an update | First start on another Mac |
   | ------------------------------------------------------------------------- | --------------------------- | -------------------------- |
   | None                                                                      | Asked again every time      | _Open Anyway_              |
   | Made by yourself (_Keychain Access → Certificate Assistant_)              | Stay                        | _Open Anyway_              |
   | _Developer ID Application_, with the notary key (Apple Developer Program) | Stay                        | Opens                      |

   Changing the certificate or the identifier in [Info.plist](../apps/desktop/packaging/Info.plist) later makes macOS ask once more. The identifier is still `local.vibe.desktop`; choose the final one before the first release.

**Every time**

1. Raise `version` in [Cargo.toml](../apps/desktop/Cargo.toml), run `cargo check` in `apps/desktop` so that `Cargo.lock` follows, and commit both.
2. Push a tag with the same version:

   ```bash
   git tag desktop-v0.2.0 && git push origin desktop-v0.2.0
   ```

3. The workflow leaves a **draft** under _Releases_. Install the packages from it on both systems and try them.
4. Press _Publish_. From then on, installed apps update themselves. A release cannot be taken back from those that have it: publish a higher version instead.

`latest.json` has the version, and the size and SHA-256 of every file, and is signed with Ed25519. An app accepts nothing without that signature and never an older version. On a Mac it also checks the signature of the new app and starts it once with `--version` before the two trade places.

## Known gaps

**Never run**

- Anything on Windows. The code for capture, sound, cameras, the copied picture, updates and the icon near the clock was only type-checked, and the installer was only compiled.
- The release workflow, Apple's notarization, and an update from GitHub. Updates were tried on a Mac with a local web server.
- A real screen, its sound, a real camera and a real microphone, on any system. The names of real microphones were read on a Mac, nothing more. So echo cancellation, hearing incoming sound exactly once, the isolation of the shared sound and changing headphones during a call are built but not proven.
- Whether the systems really leave Vibe's windows out of a shared screen. Only that the app asks for it is tested, on macOS.
- A photo from a real camera, and the system's dialog for saving it.
- Better pictures from a real camera or a real film, and on any graphics card but one of Apple's.
- The real Netflix player, with the app or without. The tests use a simulated page.
- A LiveKit server on another computer, or over `wss` with a real certificate. The tests use a real one on the same Mac, without TLS.
- Two computers, a real TURN server, a display above 60 Hz, two displays, and Intel Macs.

**Missing**

- While a tab is shared, the browser sends it at the extension's usual quality, up to 1080p at 60. The app's quality choices do not reach it, and it does not step back for a call as the app's own shares do.
- The extension works in Chrome and in browsers made from it, not in Safari or Firefox.
- On Windows, pixel conversion runs on the processor, the picture is copied through memory, and the `.exe` has no icon of its own (its shortcut has).
- If the connection drops between joining and the server's answer, the server keeps an extra seat until its reconnect grace period ends (5 minutes by default). In a room for two, that seat is the last one.
- Nothing signs the Windows app. That needs a certificate from a company that Microsoft trusts; the place for it is `packageForWindows` in [package.mjs](../apps/desktop/scripts/package.mjs), for `Vibe.exe` and for the installer.
- No third-party licence notices, and the identifier is still `local.vibe.desktop`. A public release needs both changed.
- No packages for Intel Macs or Windows on ARM (which can run the x64 one).
