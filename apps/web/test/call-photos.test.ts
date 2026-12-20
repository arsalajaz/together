import { SnapError } from "@vibe/webrtc";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { photoErrorMessage, photoFileName } from "@/lib/call-photos";
import { shotFileName, shotUrl, usePhotoStore } from "@/stores/photo-store";

describe("call photo names and messages", () => {
  it("names a photo after the person and the local time, safely", () => {
    const at = new Date(2026, 11, 19, 9, 5, 7).getTime();
    expect(photoFileName("Bob", at)).toBe("Photo of Bob 2026-12-19 at 09.05.07.jpg");
    expect(photoFileName('a/b\\c:d*e?"f<g>h|i\u0007', at)).toBe(
      "Photo of a b c d e f g h i 2026-12-19 at 09.05.07.jpg",
    );
    expect(photoFileName("  ../  ", at)).toBe("Photo of .. 2026-12-19 at 09.05.07.jpg");
    expect(photoFileName("///", at)).toBe("Photo of someone 2026-12-19 at 09.05.07.jpg");
    expect(photoFileName("Bob", at, "smooth skin")).toBe(
      "Photo of Bob 2026-12-19 at 09.05.07 (smooth skin).jpg",
    );
  });

  it("says why there is no photo", () => {
    expect(photoErrorMessage(new SnapError("not-allowed"), "Bob")).toBe(
      "Bob turned off photos of themselves.",
    );
    expect(photoErrorMessage(new SnapError("camera-off"), "Bob")).toBe("Bob’s camera is off.");
    expect(photoErrorMessage(new SnapError("unavailable"), "Bob")).toMatch(/direct connection/);
    expect(photoErrorMessage(new Error("boom"), "Bob")).toBe(
      "Couldn’t take a photo of Bob. Try again.",
    );
  });
});

describe("photo store", () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.spyOn(URL, "createObjectURL").mockImplementation(() => "blob:photo");
    vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => undefined);
  });
  afterEach(() => {
    usePhotoStore.getState().clear();
    vi.useRealTimers();
    vi.restoreAllMocks();
  });

  it("flashes the tile, then keeps the photo until it is discarded", () => {
    const store = usePhotoStore.getState();
    const id = store.start("bob", "Bob");
    expect(usePhotoStore.getState().shots).toMatchObject([{ id, status: "taking", name: "Bob" }]);
    expect(usePhotoStore.getState().flashes.bob).toBeTypeOf("number");
    vi.advanceTimersByTime(700);
    expect(usePhotoStore.getState().flashes.bob).toBeUndefined();

    const blob = new Blob([new Uint8Array([0xff, 0xd8, 0xff])], { type: "image/jpeg" });
    usePhotoStore.getState().ready(id, { blob, width: 1280, height: 720 });
    expect(usePhotoStore.getState().shots[0]).toMatchObject({
      status: "ready",
      url: "blob:photo",
      width: 1280,
      height: 720,
    });
    vi.advanceTimersByTime(60_000);
    expect(usePhotoStore.getState().shots).toHaveLength(1);

    usePhotoStore.getState().discard(id);
    expect(usePhotoStore.getState().shots).toHaveLength(0);
    expect(URL.revokeObjectURL).toHaveBeenCalledWith("blob:photo");
  });

  it("lets errors and notices go after a few seconds", () => {
    const id = usePhotoStore.getState().start("bob", "Bob");
    usePhotoStore.getState().failed(id, "Bob’s camera is off.");
    expect(usePhotoStore.getState().shots[0]).toMatchObject({ status: "failed" });
    vi.advanceTimersByTime(6_000);
    expect(usePhotoStore.getState().shots).toHaveLength(0);

    usePhotoStore.getState().notice("alice", "Alice");
    expect(usePhotoStore.getState().snappedBy).toMatchObject({ name: "Alice" });
    vi.advanceTimersByTime(2_000);
    usePhotoStore.getState().notice("carol", "Carol");
    vi.advanceTimersByTime(2_500);
    // Each notice gets its full time.
    expect(usePhotoStore.getState().snappedBy).toMatchObject({ name: "Carol" });
    vi.advanceTimersByTime(1_500);
    expect(usePhotoStore.getState().snappedBy).toBeNull();
  });

  it("keeps the original and both looks, and shows and saves the chosen one", () => {
    let made = 0;
    vi.mocked(URL.createObjectURL).mockImplementation(() => `blob:${++made}`);
    const jpeg = (byte: number) =>
      new Blob([new Uint8Array([0xff, 0xd8, byte])], { type: "image/jpeg" });
    const id = usePhotoStore.getState().start("bob", "Bob");
    usePhotoStore
      .getState()
      .ready(
        id,
        { blob: jpeg(1), width: 1280, height: 720 },
        { enhanced: jpeg(2), smooth: jpeg(3) },
      );
    const shot = () => usePhotoStore.getState().shots[0]!;
    expect(shot()).toMatchObject({
      url: "blob:1",
      looks: { enhanced: "blob:2", smooth: "blob:3" },
      look: "enhanced",
    });
    expect(shotUrl(shot())).toBe("blob:2");
    expect(shotFileName(shot())).toMatch(/^Photo of Bob \S+ at [\d.]+\.jpg$/);

    usePhotoStore.getState().setLook(id, "original");
    expect(shotUrl(shot())).toBe("blob:1");
    expect(shotFileName(shot())).toMatch(/ \(original\)\.jpg$/);
    usePhotoStore.getState().setLook(id, "smooth");
    expect(shotUrl(shot())).toBe("blob:3");
    expect(shotFileName(shot())).toMatch(/ \(smooth skin\)\.jpg$/);

    usePhotoStore.getState().discard(id);
    const revoked = vi.mocked(URL.revokeObjectURL).mock.calls.map(([url]) => url);
    expect(revoked.sort()).toEqual(["blob:1", "blob:2", "blob:3"]);
  });

  it("has only the original where this computer can't make the looks", () => {
    const id = usePhotoStore.getState().start("bob", "Bob");
    const blob = new Blob([new Uint8Array([0xff, 0xd8, 0xff])], { type: "image/jpeg" });
    usePhotoStore.getState().ready(id, { blob, width: 640, height: 480 }, null);
    const shot = () => usePhotoStore.getState().shots[0]!;
    expect(shot()).toMatchObject({ looks: null, look: "original" });
    usePhotoStore.getState().setLook(id, "enhanced");
    expect(shot().look).toBe("original");
    expect(shotUrl(shot())).toBe("blob:photo");
    expect(shotFileName(shot())).not.toContain("(");
  });

  it("drops a photo that arrives after leaving the room", () => {
    const id = usePhotoStore.getState().start("bob", "Bob");
    usePhotoStore.getState().clear();
    const blob = new Blob([new Uint8Array([0xff, 0xd8, 0xff])], { type: "image/jpeg" });
    usePhotoStore.getState().ready(id, { blob, width: 640, height: 480 });
    expect(usePhotoStore.getState().shots).toHaveLength(0);
    expect(URL.createObjectURL).not.toHaveBeenCalled();
  });
});
