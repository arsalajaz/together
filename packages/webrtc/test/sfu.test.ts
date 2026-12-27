import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { SfuLink, type SfuLocalMedia } from "../src/sfu";

// A stand-in for the parts of livekit-client that publishing uses.
const lk = vi.hoisted(() => {
  class FakeLocalTrack {
    isMuted = false;
    constructor(public mediaStreamTrack: MediaStreamTrack) {}
    mute = vi.fn(async () => {
      this.isMuted = true;
      return this;
    });
    unmute = vi.fn(async () => {
      this.isMuted = false;
      return this;
    });
    // LiveKit keeps a track's mute when its MediaStreamTrack is replaced.
    replaceTrack = vi.fn(async (track: MediaStreamTrack) => {
      this.mediaStreamTrack = track;
      return this;
    });
  }
  const published = new Map<string, FakeLocalTrack>();
  const localParticipant = {
    publishTrack: vi.fn(async (track: MediaStreamTrack, options: { source: string }) => {
      const local = new FakeLocalTrack(track);
      published.set(options.source, local);
      return { track: local };
    }),
    unpublishTrack: vi.fn(async () => undefined),
  };
  type Handler = (...args: unknown[]) => void;
  const handlers = new Map<string, Handler>();
  const remoteParticipants = new Map<string, unknown>();
  class Room {
    localParticipant = localParticipant;
    remoteParticipants = remoteParticipants;
    on(event: string, handler: Handler) {
      handlers.set(event, handler);
      return this;
    }
    async connect() {}
    async disconnect() {}
  }
  return {
    published,
    localParticipant,
    remoteParticipants,
    emit: (event: string, ...args: unknown[]) => handlers.get(event)!(...args),
    module: {
      setLogLevel: () => undefined,
      Room,
      AudioPresets: { speech: {} },
      VideoPresets: { h180: {}, h360: {} },
      RoomEvent: new Proxy({}, { get: (_, key) => String(key) }),
      Track: { Source: { Microphone: "microphone", Camera: "camera" } },
      VideoQuality: { LOW: 0, MEDIUM: 1, HIGH: 2 },
    },
  };
});

vi.mock("livekit-client", () => lk.module);

function fakeTrack(kind: "audio" | "video"): MediaStreamTrack {
  return {
    kind,
    readyState: "live",
    clone: () => fakeTrack(kind),
    stop: vi.fn(),
  } as unknown as MediaStreamTrack;
}

describe("publishing to LiveKit", () => {
  beforeEach(() => {
    lk.published.clear();
    vi.clearAllMocks();
  });

  it("mutes the camera for a network pause instead of unpublishing it", async () => {
    const link = new SfuLink({ onChange: () => undefined, onClosed: () => undefined });
    const media: SfuLocalMedia = {
      microphone: fakeTrack("audio"),
      microphoneEnabled: true,
      camera: fakeTrack("video"),
      cameraEnabled: true,
    };
    link.update(media);
    await link.connect({ url: "wss://sfu.test", token: "token", e2eeKey: null });
    const camera = lk.published.get("camera")!;
    expect(camera.isMuted).toBe(false);

    await link.update({ ...media, cameraEnabled: false });
    expect(camera.mute).toHaveBeenCalledTimes(1);
    // Switching cameras during the pause replaces the copy, which stays muted.
    const next = { ...media, camera: fakeTrack("video"), cameraEnabled: false };
    await link.update(next);
    expect(camera.replaceTrack).toHaveBeenCalledTimes(1);
    expect(camera.isMuted).toBe(true);
    await link.update({ ...next, cameraEnabled: true });
    expect(camera.unmute).toHaveBeenCalledTimes(1);
    // Subscribers kept the same publication throughout.
    expect(lk.localParticipant.publishTrack).toHaveBeenCalledTimes(2);
    expect(lk.localParticipant.unpublishTrack).not.toHaveBeenCalled();

    // Turning the camera off still releases it.
    await link.update({ ...next, camera: null });
    expect(lk.localParticipant.unpublishTrack).toHaveBeenCalledWith(camera, true);
    link.close();
  });
});

describe("receiving from LiveKit", () => {
  beforeEach(() => {
    vi.stubGlobal(
      "MediaStream",
      class {
        constructor(public tracks: MediaStreamTrack[]) {}
        getTracks() {
          return this.tracks;
        }
      },
    );
  });
  afterEach(() => {
    vi.unstubAllGlobals();
    lk.remoteParticipants.clear();
  });

  it("shows the new camera when it arrives before the old one has gone", async () => {
    const camera = () => ({
      source: "camera",
      isSubscribed: true,
      track: { mediaStreamTrack: fakeTrack("video") },
      setVideoQuality: vi.fn(),
      setEnabled: vi.fn(),
    });
    const [old, next] = [camera(), camera()];
    const trackPublications = new Map([["old", old]]);
    const bob = {
      identity: "bob",
      trackPublications,
      getTrackPublication: () => [...trackPublications.values()][0],
    };
    lk.remoteParticipants.set("bob", bob);
    const link = new SfuLink({ onChange: () => undefined, onClosed: () => undefined });
    await link.connect({ url: "wss://sfu.test", token: "token", e2eeKey: null });
    link.setVideoLimit("bob", 2);
    const shown = () => link.remote("bob")?.stream?.getTracks();
    expect(shown()).toEqual([old.track.mediaStreamTrack]);

    trackPublications.set("next", next);
    lk.emit("TrackSubscribed", next.track, next, bob);
    // In LiveKit's order: the old track is still listed while its subscription ends.
    lk.emit("TrackUnsubscribed", old.track, old, bob);
    trackPublications.delete("old");
    lk.emit("TrackUnpublished", old, bob);
    expect(shown()).toEqual([next.track.mediaStreamTrack]);
    // And it is asked for in the size that was wanted.
    expect(next.setVideoQuality).toHaveBeenLastCalledWith(1);
    link.close();
  });
});
