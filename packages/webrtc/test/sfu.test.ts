import { beforeEach, describe, expect, it, vi } from "vitest";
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
  class Room {
    localParticipant = localParticipant;
    remoteParticipants = new Map();
    on() {
      return this;
    }
    async connect() {}
    async disconnect() {}
  }
  return {
    published,
    localParticipant,
    module: {
      setLogLevel: () => undefined,
      Room,
      AudioPresets: { speech: {} },
      VideoPresets: { h180: {}, h360: {} },
      RoomEvent: new Proxy({}, { get: (_, key) => String(key) }),
      Track: { Source: { Microphone: "microphone", Camera: "camera" } },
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
