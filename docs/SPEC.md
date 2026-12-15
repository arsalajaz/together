# Vibe — AI Development Agent Instructions

## 1. Project objective

Build a production-quality, self-hosted watch-party application called **Vibe** that allows two or more users to watch content together remotely.

The application must support two primary modes:

1. **Netflix Party:** Synchronize Netflix playback across participants' browsers while each participant streams content through their own Netflix account.
2. **Screen Sharing:** Allow one participant to broadcast a browser tab, application window, or entire screen, including audio when supported, to other participants in real time.

The application should combine the core functionality of Teleparty and Discord screen sharing into a lightweight, modern, private application.

Prioritize reliability, video quality, low latency, usability, and maintainability.

## 2. Technology stack

Use the following technologies:

| Component | Technology |
|---|---|
| Language | TypeScript |
| Monorepo | Turborepo |
| Package manager | pnpm |
| Browser extension | WXT, Chrome Manifest V3 |
| Web application | Next.js, App Router |
| Frontend | React |
| Styling | Tailwind CSS |
| UI components | Shadcn/UI |
| Icons | Lucide React |
| Backend | Node.js, Fastify |
| Real-time communication | Socket.IO |
| Media streaming | Native WebRTC |
| NAT traversal | STUN and TURN |
| TURN server | Coturn |
| State management | Zustand |
| Runtime validation | Zod |
| Testing | Vitest and Playwright |
| Deployment | Docker, Docker Compose |
| Production hosting | CapRover-compatible |

Use current stable, mutually compatible dependency versions. Verify relevant browser API requirements against official documentation before implementation.

Avoid introducing unnecessary third-party services, paid APIs, or proprietary dependencies.

## 3. Project structure

Organize the application as a monorepo:

```text
vibe/
├── apps/
│   ├── web/
│   │   ├── app/
│   │   ├── components/
│   │   ├── hooks/
│   │   ├── services/
│   │   ├── stores/
│   │   └── lib/
│   ├── extension/
│   │   ├── entrypoints/
│   │   │   ├── background.ts
│   │   │   ├── netflix.content.ts
│   │   │   ├── popup/
│   │   │   └── offscreen/
│   │   ├── components/
│   │   ├── adapters/
│   │   ├── services/
│   │   └── stores/
│   └── server/
│       └── src/
│           ├── rooms/
│           ├── signaling/
│           ├── synchronization/
│           ├── participants/
│           ├── middleware/
│           └── config/
├── packages/
│   ├── shared/
│   ├── ui/
│   ├── webrtc/
│   └── socket-client/
├── infrastructure/
│   ├── coturn/
│   └── docker/
├── docs/
├── docker-compose.yml
├── turbo.json
├── pnpm-workspace.yaml
├── .env.example
└── README.md
```

Keep business logic independent of UI components. Share types, validation schemas, socket events, and reusable services between applications.

Do not duplicate functionality between the browser extension and web application.

## 4. Architectural requirements

The system consists of four primary components.

### Web application

Responsible for:

- Creating and joining rooms.
- Managing participants.
- Initiating standard browser screen sharing.
- Receiving and displaying shared streams.
- Configuring streaming quality.
- Managing room settings.
- Detecting whether the browser extension is installed.
- Facilitating Netflix Party sessions.

### Browser extension

Responsible for:

- Integrating with Netflix playback.
- Detecting playback events.
- Applying remote playback commands.
- Capturing browser tabs.
- Maintaining background capture sessions.
- Providing quick access to active rooms.
- Communicating with the web application.
- Displaying synchronization and connection status.

### Backend server

Responsible for:

- Room lifecycle management.
- Participant management.
- Session authorization.
- Authoritative Netflix playback state.
- WebRTC signaling.
- Connection recovery.
- Room mode transitions.
- Issuing temporary TURN credentials.

### STUN/TURN infrastructure

Responsible for establishing WebRTC connections between users on different networks.

Prefer direct peer-to-peer media transmission. Use TURN relay only when a direct connection cannot be established.

The Node.js application server must not proxy, process, record, or transcode media streams.

## 5. Room management

Implement a unified room system shared between Netflix Party and Screen Sharing.

Users must be able to:

- Create a private room.
- Join a room using an invitation link.
- Enter a display name.
- See connected participants.
- Leave a room.
- Rejoin after accidentally disconnecting.
- Switch between Netflix and Screen Sharing without creating another room.
- Copy an invitation link.
- Transfer room ownership.
- Remove participants as the room owner.
- Lock a room against new participants.

Example invitation URL:

```text
https://vibe.example.com/room/{roomId}
```

Use cryptographically secure, non-guessable room identifiers and authorized participant sessions.

Initially, do not require account registration. Use temporary participant identities and secure session tokens.

Design the architecture so persistent accounts can be introduced later.

### Room lifecycle

- Rooms should initially support two participants.
- Make the maximum participant count configurable.
- Preserve rooms temporarily when all participants disconnect.
- Default empty-room expiration should be 30 minutes.
- Restore participant identity following a temporary network interruption.
- Automatically transfer ownership when the owner permanently leaves.
- Do not treat a temporary disconnection as a permanent departure.

### Room state

Maintain a shared model containing:

- Room identifier.
- Room owner.
- Active viewing mode.
- Connected participants.
- Active screen-sharing presenter.
- Netflix playback state.
- Room settings.
- Creation and expiration timestamps.
- State revision number.

The server must be authoritative for room state.

## 6. Netflix Party mode

Build a dedicated Netflix integration through the browser extension.

### Required features

- Detect when a participant opens Netflix.
- Identify the currently playing movie or episode.
- Synchronize play and pause.
- Synchronize seeking forward and backward.
- Synchronize playback position.
- Synchronize playback rate where supported.
- Automatically navigate participants to the same Netflix title.
- Synchronize episode transitions.
- Detect buffering.
- Automatically correct playback drift.
- Allow manual resynchronization.
- Restore playback synchronization after reconnection.
- Support either participant controlling playback.
- Provide an optional host-only control setting.

Participants must stream Netflix content independently using their own authorized Netflix access.

Do not capture, retransmit, download, or attempt to bypass Netflix DRM.

### Netflix player adapter

Create a reusable abstraction for video-player integrations.

```typescript
interface VideoPlayerAdapter {
  initialize(): Promise<void>;
  destroy(): void;

  isAvailable(): boolean;
  getMediaId(): string | null;
  getCurrentTime(): number;
  getDuration(): number;
  getPlaybackRate(): number;

  isPaused(): boolean;
  isBuffering(): boolean;

  play(): Promise<void>;
  pause(): Promise<void>;
  seek(time: number): Promise<void>;
  setPlaybackRate(rate: number): Promise<void>;

  subscribe(
    listener: (event: PlayerEvent) => void
  ): () => void;
}
```

Implement:

```text
adapters/
├── types.ts
├── html5.adapter.ts
└── netflix.adapter.ts
```

Investigate Netflix's HTML5 video element and player behavior before selecting an integration strategy.

Use standard browser media APIs wherever practical. If page-context integration is necessary, isolate it behind the Netflix adapter.

Do not assume undocumented Netflix interfaces are stable or available.

Ensure the application gracefully reports when the Netflix integration is unavailable or incompatible.

### Netflix page lifecycle

Netflix is a single-page application.

The extension must handle:

- Client-side navigation.
- Video element replacement.
- Movie and episode transitions.
- Player initialization delays.
- Page refreshes.
- Fullscreen transitions.
- Multiple video elements.
- Preview videos.
- Different participant readiness states.

Avoid attaching duplicate event listeners or retaining references to obsolete player instances.

### Synchronization engine

Implement an authoritative playback state.

```typescript
interface PlaybackState {
  mediaId: string | null;
  mediaUrl: string | null;
  positionSeconds: number;
  playing: boolean;
  playbackRate: number;
  updatedAt: number;
  revision: number;
  updatedBy: string;
}
```

Calculate the expected playback position using the server timestamp, estimated clock offset, and elapsed time.

Implement round-trip latency measurement and clock-offset estimation.

Use the following initial drift correction thresholds:

| Drift | Behavior |
|---|---|
| Less than 250 ms | Ignore |
| 250 ms–1 second | Gradually correct playback rate when supported |
| More than 1 second | Seek to authoritative position |
| Different media ID | Navigate to matching content |

Make these thresholds configurable.

If playback-rate adjustment is unreliable on Netflix, use controlled seeking instead.

Prevent excessive seeking, oscillation, and unnecessary corrections.

### Event feedback prevention

Remote playback changes must not trigger additional outgoing playback commands indefinitely.

Implement:

- Event origin tracking.
- Unique command identifiers.
- State revision numbers.
- Remote command suppression.
- Idempotent event processing.
- Stale event rejection.
- Serialized playback command execution.

Avoid relying exclusively on fixed timeout flags to suppress playback events.

### Buffering management

When a participant experiences sustained buffering:

- Notify the room.
- Optionally pause playback for everyone.
- Wait until all required participants are ready.
- Resume playback at the synchronized position if playback was previously active.

Use debounce thresholds to prevent momentary buffering from repeatedly interrupting playback.

Make group buffering synchronization configurable.

## 7. Screen Sharing mode

Implement high-quality, low-latency screen sharing using WebRTC.

One participant acts as the presenter while other participants receive the stream.

For the initial implementation, support one active presenter at a time.

### Capture sources

Support:

1. Current browser tab.
2. Another browser tab.
3. Application window.
4. Entire desktop screen.

Use:

- `navigator.mediaDevices.getDisplayMedia()` for standard browser capture.
- `chrome.tabCapture` for extension-based tab capture.
- Chrome offscreen documents for background capture and media handling when appropriate.

Respect all browser capture permission and user-interaction requirements.

Never silently begin capturing a screen or tab.

### Audio requirements

Support:

- Browser tab audio.
- System audio where supported.
- Stereo audio where available.
- Viewer volume control.
- Viewer mute and unmute.
- Presenter audio-sharing toggle.
- Automatic audio track detection.

For shared media audio, avoid applying microphone-oriented noise suppression, echo cancellation, or automatic gain control when these settings would degrade media playback.

If Chrome tab capture suppresses local tab audio, restore local playback using an appropriate AudioContext-based solution.

Do not capture microphone audio unless explicitly requested by the user.

### Streaming quality

Provide the following configurable quality presets:

| Resolution | Frame rate | Target maximum bitrate |
|---|---:|---:|
| 480p | 30 FPS | 1 Mbps |
| 720p | 30 FPS | 2.5 Mbps |
| 720p | 60 FPS | 4 Mbps |
| 1080p | 30 FPS | 5 Mbps |
| 1080p | 60 FPS | 8 Mbps |
| 1440p | 30 FPS | 10 Mbps |
| 1440p | 60 FPS | 15 Mbps |
| 4K | 30 FPS | 18 Mbps |
| 4K | 60 FPS | 25 Mbps |

Default to 1080p at 60 FPS, subject to device and network capabilities.

These are quality targets, not guaranteed output resolutions or bitrates.

Use WebRTC sender parameters and capture constraints to apply settings.

The application must:

- Adapt to available bandwidth.
- Support changing quality during an active session.
- Prefer hardware encoding when the browser supports it.
- Avoid unnecessary transcoding.
- Detect dropped frames and degraded connections.
- Display actual stream resolution and frame rate.
- Preserve audio quality during network degradation.
- Allow users to prioritize motion or image clarity.

### Codec support

Negotiate supported codecs between peers.

Consider:

- H.264.
- VP8.
- VP9.
- AV1.

Do not force codecs that are unsupported by either participant.

Expose codec selection as an advanced setting only when supported.

### WebRTC implementation

Use native `RTCPeerConnection`.

Implement:

- SDP offer and answer exchange.
- ICE candidate exchange.
- Trickle ICE.
- STUN configuration.
- TURN fallback.
- ICE restart.
- Connection recovery.
- Track replacement.
- Stream cleanup.
- Negotiation collision handling.
- Peer connection lifecycle management.

Implement the WebRTC perfect negotiation pattern or an equivalently robust negotiation mechanism.

Queue ICE candidates received before the remote description is ready.

For the initial two-participant use case, use a peer-to-peer architecture.

If more viewers join, maintain separate peer connections and document the resulting presenter upload bandwidth requirements.

Do not introduce an SFU unless future scalability requirements justify it.

> **Amendment (2026-12-14, [DECISIONS.md D33](DECISIONS.md#d33-calls-of-three-or-more-move-to-livekit-when-it-is-configured)):** calls of three or more move to a LiveKit SFU when one is configured. Screen sharing and calls of two stay peer to peer.

### Stream viewer

The viewer must support:

- Fullscreen.
- Picture-in-picture where supported.
- Volume adjustment.
- Mute and unmute.
- Theater mode.
- Responsive sizing.
- Correct aspect ratio.
- Loading and reconnecting indicators.
- Stream quality statistics.
- Connection failure messages.

Handle browser autoplay restrictions by providing a clear user-interaction prompt.

The viewer must not require the browser extension.

Support viewing from desktop and mobile browsers where WebRTC playback is available.

### Presenter controls

The presenter must be able to:

- Start sharing.
- Stop sharing.
- Change the capture source.
- Enable or disable shared audio.
- Change streaming quality.
- View connection statistics.
- Transfer presenting privileges.

Detect when screen sharing is terminated through the browser's native sharing controls.

Immediately notify all participants when sharing ends.

### Protected content

Some websites and applications prevent screen capture through DRM or operating-system protections.

Do not attempt to bypass these restrictions.

Document that protected content may appear black, blank, or otherwise unavailable during screen sharing.

## 8. Real-time communication protocol

Use strongly typed Socket.IO events with shared Zod validation schemas.

Separate client-to-server and server-to-client event definitions.

### Room events

```text
room:create
room:join
room:leave
room:resume
room:state
room:mode:change
room:settings:update
room:owner:transfer
room:lock
room:error
```

### Participant events

```text
participant:joined
participant:left
participant:updated
participant:disconnected
participant:reconnected
participant:remove
participant:ready
```

### Netflix events

```text
netflix:media:change
netflix:play
netflix:pause
netflix:seek
netflix:rate:change
netflix:buffering:start
netflix:buffering:end
netflix:ready
netflix:state
netflix:sync:request
netflix:sync:response
```

### Screen sharing events

```text
screen:start
screen:stop
screen:presenter:change
screen:state
screen:quality:update
```

### WebRTC signaling events

```text
webrtc:offer
webrtc:answer
webrtc:ice-candidate
webrtc:restart
webrtc:disconnect
```

Validate every incoming payload.

Verify that the sender is authorized to perform the requested action.

Scope WebRTC signaling messages to their intended participants rather than broadcasting them to an entire room.

Use acknowledgments for important operations.

## 9. Browser extension requirements

Use WXT and Chrome Manifest V3.

Initially target Chrome and Chromium-based desktop browsers.

### Extension popup

The extension popup should display:

- Current connection status.
- Active room.
- Participants.
- Current viewing mode.
- Create room action.
- Join room action.
- Copy invitation link.
- Netflix synchronization status.
- Start tab sharing action.
- Stop sharing action.
- Open full web application.
- Leave room action.

The popup must not be responsible for maintaining the actual media session.

Closing the popup must not terminate screen sharing or disconnect the user from the room.

### Background architecture

Account for Manifest V3 service worker suspension.

Do not assume the background service worker will remain active indefinitely.

Use offscreen documents for appropriate DOM-dependent capture and media operations.

Persist only the session metadata necessary to restore extension state.

Implement a typed extension messaging protocol between:

- Popup.
- Background service worker.
- Netflix content script.
- Main-world integration script, if required.
- Offscreen document.
- Web application.

Validate messages crossing execution-context boundaries.

### Permissions

Request only the permissions required for implemented features.

Potential permissions include:

```text
storage
activeTab
tabCapture
offscreen
scripting
```

Add permissions only when justified.

Restrict Netflix host permissions to relevant Netflix origins and restrict external web application communication to trusted application origins.

Avoid requesting unrestricted access to all websites when it is unnecessary.

Do not load or execute remotely hosted code.

### Extension installation

Provide documentation for:

- Development installation.
- Loading an unpacked extension.
- Generating a production extension build.
- Configuring the production backend URL.
- Updating the extension.
- Preparing for future Chrome Web Store publication.

## 10. Web application pages

### Landing page — `/`

Provide a simple, polished landing page containing:

- Vibe branding.
- Create room button.
- Join room input.
- Netflix Party introduction.
- Screen Sharing introduction.
- Extension installation guidance.

Avoid unnecessary marketing sections.

### Room page — `/room/[roomId]`

This is the primary application interface.

Include:

- Active viewing mode selector.
- Participant list.
- Room invitation link.
- Connection status.
- Main content or stream viewer.
- Playback synchronization information.
- Screen-sharing controls.
- Settings.
- Leave room action.

### Settings

Include settings for:

- Display name.
- Default streaming resolution.
- Default frame rate.
- Maximum streaming bitrate.
- Codec preference where supported.
- Automatic synchronization.
- Synchronize buffering.
- Host-only Netflix controls.
- Theme preference.
- Advanced connection diagnostics.

Persist non-sensitive user preferences locally.

## 11. User interface and design

Build a polished interface inspired by modern communication and media applications.

Use Shadcn/UI components where appropriate.

### Visual direction

- Modern, minimal design.
- Dark mode as the default.
- Light mode support.
- Neutral background colors.
- Indigo or violet accent color.
- Subtle borders.
- Consistent typography.
- Smooth but restrained animations.
- Accessible contrast.
- Responsive layouts.

Avoid excessive gradients, decorative cards, oversized headings, and unnecessary animations.

### Desktop room layout

Use a large central viewing area with a collapsible participant and settings sidebar.

The header should contain the room name, viewing mode, and invitation controls.

The bottom control bar should contain the most relevant actions for the current mode.

Maximize the available viewing area when a stream is active.

### Netflix mode interface

Display:

- Current movie or episode when reliably available.
- Each participant's readiness.
- Playback synchronization status.
- Current playback position.
- Playback drift.
- Buffering indicators.
- Manual synchronization button.
- Open Netflix button.

Do not recreate or embed Netflix's actual video player in the web application.

### Screen-sharing interface

Display:

- Shared video in the main viewing area.
- Presenter's name.
- Current resolution and frame rate.
- Stream connection status.
- Fullscreen and theater controls.
- Audio controls.
- Streaming quality settings.

Hide nonessential controls while the user is watching.

## 12. Connection diagnostics

Use the WebRTC `getStats()` API to collect connection statistics.

Expose:

- Actual video resolution.
- Actual frame rate.
- Incoming and outgoing bitrate.
- Round-trip time.
- Packet loss.
- Jitter.
- Dropped frames.
- Negotiated codec.
- Direct or relayed connection type.
- Connection state.

Display a simplified connection indicator by default:

```text
Excellent
Good
Fair
Poor
Reconnecting
Disconnected
```

Provide a detailed diagnostics panel for troubleshooting.

Keep statistics collection efficient and avoid unnecessary high-frequency UI updates.

Do not transmit detailed diagnostics to external analytics services.

## 13. Security and privacy

Implement security from the beginning.

Required protections:

- Cryptographically secure room identifiers.
- Short-lived session authorization tokens.
- Secure room invitation handling.
- Server-side authorization.
- Socket.IO origin validation.
- Rate limiting.
- Payload validation.
- Room capacity limits.
- Maximum payload sizes.
- Secure TURN authentication.
- HTTPS and secure WebSocket support.
- Cross-site scripting protection.
- Proper Content Security Policy.
- Explicit screen-capture permissions.

Additional requirements:

- Do not store screen-sharing content.
- Do not record media streams.
- Do not collect browsing history.
- Do not collect Netflix credentials or authentication cookies.
- Do not expose internal server secrets to clients.
- Do not use permanent public TURN credentials.
- Do not expose participant network addresses in the UI.
- Redact credentials, invitation tokens, and sensitive session information from logs.

Use WebRTC's encrypted media transport.

Document that direct peer-to-peer connections may reveal network addressing information to the other peer, and that TURN providers can observe connection metadata.

## 14. State management and persistence

Initially, do not require a database.

Store active room state in server memory.

Design a `RoomRepository` abstraction so Redis or another persistence layer can be introduced later.

Use Zustand for client-side application state.

Separate:

- Room state.
- Participant state.
- Playback state.
- Screen-sharing state.
- Peer connection state.
- User preferences.
- Diagnostics state.

Do not persist active WebRTC objects or media streams in serialized application storage.

Document that in-memory rooms will be lost when the backend restarts.

Initially deploy the backend as a single instance. Do not assume multiple Socket.IO instances can share in-memory room state.

## 15. Deployment requirements

The entire application must be self-hostable.

Provide Dockerfiles for:

- Next.js web application.
- Node.js backend.

Provide Docker Compose configuration for local and self-hosted deployment with:

- Web application.
- Backend.
- Coturn.

Ensure the backend is compatible with CapRover and reverse proxies that support WebSocket upgrades.

Provide instructions for deploying Coturn with the appropriate TCP and UDP listeners, public IP configuration, and relay port ranges.

Do not assume TURN traffic can be routed through a standard HTTP reverse proxy.

### Environment variables

Provide a documented `.env.example` containing variables similar to:

```env
NODE_ENV=development

WEB_PORT=3000
SERVER_PORT=4000

PUBLIC_WEB_URL=http://localhost:3000
PUBLIC_SOCKET_URL=http://localhost:4000

ALLOWED_ORIGINS=http://localhost:3000

ROOM_MAX_PARTICIPANTS=2
ROOM_EXPIRATION_MINUTES=30

SESSION_SECRET=

TURN_URLS=
TURN_SHARED_SECRET=
TURN_REALM=
TURN_CREDENTIAL_TTL_SECONDS=3600

LOG_LEVEL=info
```

Clearly distinguish public configuration from server-only secrets.

Do not commit actual credentials.

### Infrastructure requirements

- Production HTTPS.
- Secure WebSocket connections.
- Health-check endpoints.
- Graceful shutdown.
- Automatic service restart.
- Structured logging.
- Configurable CORS.
- WebSocket-compatible reverse proxy configuration.
- Production TURN configuration.
- Development setup with minimal manual configuration.

## 16. Testing requirements

### Unit tests

Test:

- Room creation and expiration.
- Participant joining and leaving.
- Ownership transfer.
- Session restoration.
- Authorization.
- Playback position calculation.
- Clock-offset estimation.
- Drift correction.
- Event feedback prevention.
- State revision handling.
- Socket event validation.
- TURN credential generation.

### Integration tests

Test:

- Two participants joining a room.
- Switching viewing modes.
- Playback event propagation.
- Reconnection.
- Room locking.
- Unauthorized room operations.
- WebRTC signaling.
- Presenter ownership.
- Participant cleanup.
- Buffering coordination.

### End-to-end tests

Use Playwright where applicable.

Create a local HTML5 video-player test harness to test synchronization independently of Netflix.

Test:

- Room creation.
- Invitation links.
- Joining rooms.
- Participant visibility.
- Play and pause synchronization.
- Seeking.
- Reconnection.
- Stream viewer controls.
- Responsive layouts.
- Theme switching.
- Error states.

Use synthetic media streams for automated WebRTC tests where possible.

Netflix integration, actual desktop capture, system audio, and cross-network TURN fallback must also receive documented manual testing.

Do not claim Netflix synchronization works solely because mocked tests pass.

## 17. Development phases

Implement the project incrementally in the following order.

### Phase 1 — Project foundation

- Initialize the monorepo.
- Configure TypeScript, linting, and formatting.
- Set up Next.js.
- Set up WXT.
- Set up the backend.
- Configure shared packages.
- Establish the design system.
- Configure local development commands.

### Phase 2 — Rooms and communication

- Implement room creation.
- Implement invitation links.
- Implement participant management.
- Implement Socket.IO events.
- Implement session authorization.
- Implement room state synchronization.
- Build the initial room interface.
- Implement reconnection.

### Phase 3 — WebRTC screen sharing

- Implement browser-based screen capture.
- Implement WebRTC signaling.
- Establish peer-to-peer connections.
- Implement remote stream playback.
- Implement shared audio.
- Implement stop-sharing behavior.
- Implement fullscreen and volume controls.
- Implement connection statistics.

### Phase 4 — Streaming quality and reliability

- Implement quality presets.
- Implement bitrate controls.
- Implement adaptive behavior.
- Implement ICE restart.
- Implement TURN fallback.
- Implement connection recovery.
- Implement presenter switching.
- Implement mobile viewer compatibility.

### Phase 5 — Browser extension

- Implement the popup.
- Implement background messaging.
- Implement web application integration.
- Implement Chrome tab capture.
- Implement offscreen media handling.
- Ensure popup closure does not interrupt streaming.
- Implement extension session recovery.

### Phase 6 — Netflix integration

- Investigate Netflix player behavior.
- Implement the Netflix player adapter.
- Detect playback and navigation events.
- Implement synchronization commands.
- Implement media matching.
- Implement drift correction.
- Implement buffering synchronization.
- Implement episode transitions.
- Implement manual resynchronization.

### Phase 7 — Unified experience

- Integrate Netflix and Screen Sharing into the same room.
- Implement seamless viewing-mode transitions.
- Improve participant readiness indicators.
- Implement settings.
- Polish desktop and mobile interfaces.
- Add error handling and notifications.
- Improve accessibility.

### Phase 8 — Production readiness

- Complete security review.
- Complete automated testing.
- Complete manual integration testing.
- Configure Docker builds.
- Configure Coturn.
- Document CapRover deployment.
- Document browser extension installation.
- Optimize production builds.
- Complete project documentation.

## 18. MVP acceptance criteria

The MVP is complete when the following conditions are satisfied:

1. Two users on different networks can join the same private room.
2. Both participants can see each other's connection status.
3. Either participant can initiate screen sharing.
4. The other participant can receive video and supported shared audio.
5. The viewer can watch without installing the extension.
6. Screen sharing supports configurable quality presets.
7. Closing the extension popup does not terminate tab sharing.
8. Direct WebRTC connections work when network conditions permit.
9. TURN fallback works when direct connectivity fails.
10. Both participants can open the same Netflix movie or episode.
11. Play, pause, and seek actions synchronize reliably.
12. Netflix playback drift is corrected automatically.
13. Sustained buffering can pause both participants.
14. Temporary network interruptions do not require creating a new room.
15. Participants can switch between Netflix and Screen Sharing without leaving the room.
16. Unauthorized users cannot manipulate room state.
17. The application can be built and deployed using the provided instructions.

Target Netflix synchronization within approximately 500 milliseconds during stable playback under normal network conditions.

Target screen-sharing latency below one second under favorable network conditions.

Treat these as measurable performance goals, not guaranteed results.

## 19. Explicitly out of scope

Do not implement the following during the MVP:

- Text chat.
- Voice chat.
- Webcam video calls.

> **Amendment (2026-12-06, [DECISIONS.md D27](DECISIONS.md#d27-audio-and-video-calls-as-a-peer-to-peer-mesh-beside-screen-sharing)):** voice chat and webcam video calls were added after the MVP at the owner's request. They are a native WebRTC peer-to-peer mesh between call members, using the same signaling server and STUN/TURN; the server still never proxies, processes, records or transcodes media. The microphone and camera are only requested after an explicit click. See [CALLS.md](CALLS.md).

> **Amendment (2026-12-14, [DECISIONS.md D33–D34](DECISIONS.md#d33-calls-of-three-or-more-move-to-livekit-when-it-is-configured)):** with a LiveKit server configured, calls of three or more go through it. A plain text chat, kept only in the server's memory, was added.
- Public room discovery.
- Social profiles.
- Friends lists.
- Subscriptions.
- Payments.
- Advertising.
- User analytics.
- Video recording.
- Video downloads.
- DRM circumvention.
- Dedicated integrations for other streaming services.
- Native mobile applications.
- Enterprise authentication.
- Large-scale media broadcasting.

Keep the architecture extensible without prematurely implementing these features.

## 20. Development agent operating instructions

Act as a senior full-stack engineer responsible for delivering a working application.

Follow these instructions throughout development:

- Inspect the existing repository before modifying files.
- Preserve existing working code.
- Create an implementation plan before major architectural changes.
- Implement actual functionality, not placeholder interfaces.
- Avoid mock data in production features.
- Do not leave unfinished buttons or nonfunctional controls.
- Use strict TypeScript.
- Avoid `any` unless technically necessary and documented.
- Keep components focused and reusable.
- Separate UI from transport and synchronization logic.
- Validate external inputs at runtime.
- Handle errors and asynchronous cleanup.
- Prevent memory leaks and duplicate event listeners.
- Avoid unnecessary abstractions and dependencies.
- Run linting, type checking, tests, and builds after each major phase.
- Fix errors before proceeding to dependent functionality.
- Do not hide failing tests or disable type checks to make builds pass.
- Verify browser-specific behavior rather than assuming API compatibility.
- Document any limitations that cannot be resolved.
- Never claim a feature has been verified when it has only been implemented or mocked.

Maintain the following documentation throughout development:

```text
README.md
docs/ARCHITECTURE.md
docs/DEVELOPMENT.md
docs/DEPLOYMENT.md
docs/NETFLIX_INTEGRATION.md
docs/WEBRTC.md
docs/SECURITY.md
docs/TESTING.md
docs/PROGRESS.md
docs/DECISIONS.md
```

For each completed phase, record:

- Implemented functionality.
- Important architectural decisions.
- Files created or modified.
- Tests performed.
- Known limitations.
- Remaining tasks.

Make reasonable engineering decisions independently rather than repeatedly requesting clarification about minor implementation details.

Only introduce changes to the project's scope when technically necessary, and document the reasoning.

## 21. Initial execution instructions

Begin by inspecting the repository and available development environment.

Then:

1. Produce a concise implementation plan.
2. Identify major technical risks and dependencies.
3. Initialize the monorepo if it does not already exist.
4. Implement the foundational architecture.
5. Implement room management and signaling.
6. Build a working browser-to-browser screen-sharing vertical slice.
7. Validate actual media transmission.
8. Continue through the remaining development phases.

Do not spend the initial implementation exclusively on UI polish.

Prioritize establishing working end-to-end functionality before expanding the interface.

The final deliverable must be a working, documented, maintainable, self-hosted application—not merely an architectural proposal or visual prototype.

Begin implementation now.