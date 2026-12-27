# Netflix integration

> **Verification status: not verified on real Netflix.** This integration has been tested with unit tests, with the shared sync engine running in two real browsers (the `/harness` page), and with end-to-end tests that load the real extension against a **simulated** Netflix page (`apps/web/e2e/fixtures/fake-netflix.html`). It has never been run against netflix.com. Netflix's page structure and player object are undocumented and change without notice. Use the [manual test plan](#manual-test-plan) before relying on it.

## What it does and does not do

Each participant watches Netflix in their own browser, signed in to their own account. The extension observes and controls the participant's local player so that every player follows the room's playback state:

- play and pause
- seek
- playback rate
- the current title or episode (other players navigate to it)
- waiting for participants who are buffering (optional)

It does **not**:

- capture, stream, record or relay Netflix video. (If someone shares a Netflix tab in Screen Sharing mode, Netflix's DRM normally makes the capture black; Vibe makes no attempt to get around that.)
- read cookies, credentials, profiles, viewing history or any network traffic
- inject network requests to Netflix's APIs
- work with any other streaming service

## Components

| Piece                  | File                                                   | World    | Role                                                                                                           |
| ---------------------- | ------------------------------------------------------ | -------- | -------------------------------------------------------------------------------------------------------------- |
| Netflix content script | `apps/extension/entrypoints/netflix.content.ts`        | isolated | Watches the page and runs `NetflixSync`                                                                        |
| `NetflixSync`          | `apps/extension/lib/netflix-sync.ts`                   | isolated | Creates and stops the `SyncController` and bridges it to the background worker                                 |
| `NetflixAdapter`       | `apps/extension/adapters/netflix.adapter.ts`           | isolated | `VideoPlayerAdapter` for Netflix: finds the player's `<video>`, reads the title, seeks through the page script |
| Page-world script      | `apps/extension/entrypoints/netflix-main.content.ts`   | MAIN     | Performs seeks through Netflix's own player object                                                             |
| `SyncController`       | `packages/shared/src/playback/controller.ts`           | —        | The platform-independent sync engine (also used by `/harness`)                                                 |
| Background worker      | `apps/extension/entrypoints/background.ts`             | —        | Tracks which tab is the room's Netflix tab and routes messages                                                 |
| Offscreen session host | `apps/extension/entrypoints/offscreen/session-host.ts` | —        | Holds the room socket; sends commands and readiness to the server                                              |

Both content scripts match only `https://www.netflix.com/*`, the extension's only host permission.

With the [desktop app](DESKTOP.md#watching-netflix), the extension joins with a code instead of a session from the web app. Everything from the background worker on is the same.

## Data flow

```text
 <video> events ──► NetflixAdapter ──► SyncController ──netflix:command──► background ──► offscreen ──► server
                                          ▲                                                               │
                                          └────── netflix "playback" push ◄── background ◄── offscreen ◄──┘
                                                  (authoritative state + origin commandId)
```

1. A user action (click, keyboard, Netflix controls) produces a media element event.
2. The `SyncController` compares the player with the authoritative state. If they differ, and the event isn't one the controller caused itself, it sends a command with `baseRevision` and a fresh `commandId`.
3. The server validates the command, bumps the revision and broadcasts `netflix:state`. Every participant's extension (offscreen host → background → Netflix tab) applies the new state. The originator recognises its own `commandId` and does nothing.
4. Every second the controller measures drift against `position + (serverNow − updatedAt) × rate` and corrects it (see [Drift](#drift)).

The content script's server clock is `Date.now() + clockOffsetMs`. The offset comes from the offscreen host's NTP-style clock sync.

## Which tab is synchronized

- The **most recently loaded** Netflix tab says `netflix:hello` and becomes the room's Netflix tab (`netflixTabId` in `chrome.storage.session`). Messages from any other Netflix tab are ignored, and its commands are refused.
- The controller runs only while all of these hold:
  - the extension's session is connected;
  - the room is in **Netflix mode**;
  - the tab is the room's Netflix tab.

  When any of these stops being true (for example, someone switches the room to Screen Sharing), the controller stops and the player is left alone.

- The web app's **Open Netflix** button and the popup's equivalent open the room's current title, or the Netflix home page if the room has none yet. Both reuse the room's Netflix tab when it is still open.

## Finding the player

Netflix is a single-page application: the `<video>` element is created, replaced and removed as you browse. The content script re-resolves the player:

- on `wxt:locationchange` (history navigation)
- on DOM mutations (throttled to once per 250 ms)
- on `fullscreenchange`

`findVideo()` only looks for a player on `/watch/<id>` pages, so preview and billboard videos on browse pages are never controlled. Among the page's videos it prefers one inside the watch player container (`.watch-video` or `[data-uia="video-canvas"]`), and otherwise the largest loaded one. The shared `Html5VideoAdapter` attaches listeners with an `AbortController`. When the element is replaced, the old listeners are removed and an `availability` event fires, so listeners are never duplicated.

## Media identity and titles

- **Media id** = `netflix:<id>` from the `/watch/<id>` path. Each episode has its own id.
- **Media URL** = `https://www.netflix.com/watch/<id>`. The server derives it from the media id, so clients cannot send arbitrary URLs. Navigation only goes to URLs that match this shape (`safeWatchUrl`).
- **Title** is read from the player overlay (`[data-uia="video-title"]`) as "Show · Episode" and cached per media id, because the overlay hides during playback. If it isn't found, the room shows the media id instead. Titles are cosmetic, and nothing depends on them.

## Page-world seeking

Setting `video.currentTime` on Netflix's video element is known to break its player (error screens and desynchronized audio). Seeks therefore go through the player object Netflix exposes on the page:

```text
window.netflix.appContext.state.playerApp.getAPI().videoPlayer
  .getVideoPlayerBySessionId(<the "watch…" session id>).seek(milliseconds)
```

- That object is only reachable from the page's own JavaScript world, so a small MAIN-world content script performs the call.
- The isolated script talks to it with `CustomEvent`s whose `detail` is a JSON string, so no objects cross worlds.
- Each request has an id and a 1.5 s timeout. Requests and responses are validated (`apps/extension/lib/netflix-page.ts`).
- Every property access is feature-detected. If the interface is missing or throws, the seek fails with a `PlayerError` and the sync status reports it. The controller never falls back to `currentTime`.
- After a successful call, the adapter waits for the video's `seeked` event (10 s timeout).

Play, pause and playback rate use the standard `HTMLMediaElement` methods on the player's `<video>`.

## Episode transitions and choosing titles

- When a participant opens a different title or episode (manually, through _Next episode_, or by autoplay), the controller sees a `media` event. Once the player has loaded, it proposes the new media to the room with its position and playing state.
- The other participants' controllers see a media id that differs from their own and navigate to the room's watch URL. The phase shows `navigating` until the new player loads, and the position is then applied.
- Navigation is de-duplicated for 15 s, so a slow page load doesn't trigger repeated navigations.
- When the room has no media yet, the first participant whose player loads offers what they are watching.
- With **host-only controls** on, only the owner can change media. If a non-owner opens another title, the controller navigates them back to the room's title and the popup says only the owner controls playback. Play, pause and seek attempts by non-owners are reverted the same way.

## Drift

Thresholds come from `packages/shared/src/sync/drift.ts`:

| Drift        | Action                                                                                                                                                 |
| ------------ | ------------------------------------------------------------------------------------------------------------------------------------------------------ |
| < 250 ms     | Nothing. An active rate correction continues until drift is under 80 ms (hysteresis).                                                                  |
| 250 ms – 1 s | Gradual correction: playback rate ×0.95 (ahead) or ×1.05 (behind). Netflix supports 0.5×–1.5×, so the Netflix adapter uses `midDriftStrategy: "rate"`. |
| > 1 s        | Seek to the expected position (through the page script).                                                                                               |

- Corrective seeks are spaced at least 3 s apart.
- After 4 seeks within 60 s, the minimum interval doubles each time, up to 16×. It resets once playback stays in sync.
- Turning off **auto-sync** in room settings disables drift correction; explicit play, pause and seek still propagate.
- **Resync** (web app or popup) forces the authoritative state onto every player.

## Buffering

- When the player has been buffering for 1.5 s (the `waiting` event, or a playing element with `readyState < HAVE_FUTURE_DATA`), the participant reports it.
- With **Wait for buffering** on, the server pauses the room with a hold. It resumes when everyone has caught up, or after `BUFFERING_HOLD_TIMEOUT_SECONDS` (default 30 s).
- With the setting off, the report only appears in the participant list.

## Lifecycle cases

| Case                                                   | Behaviour                                                                                                                                                                                 |
| ------------------------------------------------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| Player still loading, or settling after a load         | Events are ignored for 2 s after the player (re)loads, so Netflix's own initialization (auto-resume position, autoplay) is not broadcast as a user action.                                |
| Autoplay blocked                                       | Phase `blocked`; the user's next play click unblocks it and the state is re-applied.                                                                                                      |
| Netflix tab reloaded                                   | The new page says hello again and receives the current state.                                                                                                                             |
| Tab closed, or navigated away from Netflix             | The extension stays in the room and forgets the tab; the popup offers _Open Netflix_ again.                                                                                               |
| Extension reloaded or updated                          | The content script is invalidated and cleans up its observers and listeners. Reload the Netflix tab to reconnect.                                                                         |
| Service worker suspended                               | Room state lives in the offscreen document; the background reloads metadata from `chrome.storage.session` when it wakes.                                                                  |
| Socket reconnect                                       | The offscreen host resumes the session and pushes the latest state; the controller reconciles.                                                                                            |
| Profile picker, "Are you still watching?", ads, errors | The `<video>` disappears or pauses. The adapter reports the player as unavailable, or the pause is treated as a user pause. Netflix overlays that pause playback **will pause the room**. |

## Known limitations

- **Unverified against real Netflix** (see the top of this page). The selectors (`.watch-video`, `[data-uia="video-canvas"]`, `[data-uia="video-title"]`) and the player object path are based on Netflix's current web player and may change.
- Netflix regional catalogues differ. If a participant cannot play the room's title, their player shows Netflix's error page and they stay in `navigating` or `unavailable`.
- Ads (on ad-supported plans) play at different times for different people. Sync resumes after the ad, but participants on ad tiers will drift during ads.
- Netflix's "skip intro" and "next episode" countdowns are separate actions per participant; whoever skips first moves everyone.
- Only `www.netflix.com` in Chrome (or Chromium-based browsers that support MV3 and `chrome.offscreen`).
- Only one Netflix tab per browser is synchronized: the most recently loaded one.

## Manual test plan

Run with two Chrome profiles (A and B), each with its own Netflix account, the extension built for your Vibe deployment, and a title available in both regions.

1. **Setup.** A creates a room in the web app and switches to Netflix mode; B joins. The setup checklist for both shows _Extension_ and _Connected_ checked.
2. **Open title.** A clicks _Open Netflix_ and starts an episode. Expected: B's tab navigates to the same episode within a few seconds, and both show _Ready_.
3. **Play/pause.** A pauses, then B plays. Expected: the other player follows in under 1 s. The status stays `synced` with drift under 250 ms.
4. **Seek.** A drags the scrubber forward 10 minutes, then B uses the ←/→ keys (10 s). Expected: the other follows; no repeated seeking back and forth.
5. **Rate.** A selects 1.25× in Netflix's speed menu. Expected: B switches to 1.25×.
6. **Drift.** Throttle B's network in DevTools for 20 s, then remove the throttle. Expected: B catches up with a rate correction (small drift) or one seek (large drift).
7. **Buffering hold.** Turn on _Wait for buffering_. Throttle B to "Slow 3G". Expected: when B buffers, A pauses and resumes when B is ready (or after 30 s).
8. **Next episode.** Let an episode end (or press _Next episode_). Expected: the other participant navigates to the same next episode.
9. **Host-only.** Turn on host-only controls. B pauses. Expected: B's player returns to playing, and B's extension popup says only the owner controls playback.
10. **Reload / reconnect.** Reload B's Netflix tab; turn B's network off and on. Expected: B rejoins sync without manual steps.
11. **Mode switch.** Switch the room to Screen Sharing. Expected: Netflix players are no longer controlled.
12. **Seeking failure.** In DevTools on the Netflix tab (top frame), run `delete window.netflix`, then seek from the other profile. Expected: the sync status reports that the player interface is unavailable and nothing breaks; reload restores it.

Record the Chrome version, date and results in [TESTING.md](TESTING.md) when you run this plan.
