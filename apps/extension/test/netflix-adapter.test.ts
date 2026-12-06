// @vitest-environment-options {"url": "https://www.netflix.com/watch/8123"}
import { JSDOM } from "jsdom";
import { describe, expect, it } from "vitest";
import {
  NetflixAdapter,
  NetflixPageBridge,
  pickPlayerVideo,
  readNetflixTitle,
} from "@/adapters/netflix.adapter";
import { PAGE_REQUEST_EVENT, PAGE_RESPONSE_EVENT, parsePageRequest } from "@/lib/netflix-page";

function page(url: string, body: string) {
  return new JSDOM(`<!doctype html><body>${body}</body>`, { url });
}

describe("player selection", () => {
  it("prefers videos inside the watch player, then the largest loaded one", () => {
    const a = { id: "preview", inPlayer: false, area: 900, readyState: 4 };
    const b = { id: "player", inPlayer: true, area: 100, readyState: 0 };
    const c = { id: "unloaded", inPlayer: false, area: 5000, readyState: 0 };
    expect(pickPlayerVideo([a, b, c])?.id).toBe("player");
    expect(pickPlayerVideo([a, c])?.id).toBe("preview");
    expect(pickPlayerVideo([])).toBeNull();
  });

  it("reads show and episode titles from the player overlay", () => {
    const dom = page(
      "https://www.netflix.com/watch/1",
      '<div data-uia="video-title"><h4>Show</h4><span>S1:E2</span><span>Pilot</span></div>',
    );
    expect(readNetflixTitle(dom.window.document)).toBe("Show · S1:E2 · Pilot");
    expect(
      readNetflixTitle(page("https://www.netflix.com/watch/1", "").window.document),
    ).toBeNull();
  });
});

describe("NetflixAdapter", () => {
  it("identifies the media from the URL and finds the player video only on watch pages", async () => {
    // Uses the test environment's own document (URL set above) so element listeners share its realm.
    document.body.innerHTML =
      '<div class="billboard"><video id="preview"></video></div><div class="watch-video"><video id="main"></video></div>';
    const adapter = new NetflixAdapter(new NetflixPageBridge(window), document);
    await adapter.initialize();
    expect(adapter.getMediaId()).toBe("netflix:8123");
    expect((adapter as unknown as { video: HTMLVideoElement | null }).video?.id).toBe("main");
    // Metadata is not loaded in jsdom, so the player is not controllable yet.
    expect(adapter.isAvailable()).toBe(false);

    const events: string[] = [];
    adapter.subscribe((event) => events.push(event.type));
    history.pushState({}, "", "/browse");
    adapter.refresh();
    expect(adapter.getMediaId()).toBeNull();
    expect((adapter as unknown as { video: HTMLVideoElement | null }).video).toBeNull();
    expect(events).toContain("media");
    adapter.destroy();
    history.pushState({}, "", "/watch/8123");
  });

  it("keeps the last overlay title for the same media", async () => {
    const dom = page(
      "https://www.netflix.com/watch/1",
      '<div data-uia="video-title"><h4>Movie</h4></div>',
    );
    const adapter = new NetflixAdapter(
      new NetflixPageBridge(dom.window as unknown as Window),
      dom.window.document,
    );
    expect(adapter.getTitle()).toBe("Movie");
    dom.window.document.querySelector('[data-uia="video-title"]')?.remove();
    expect(adapter.getTitle()).toBe("Movie");
    dom.reconfigure({ url: "https://www.netflix.com/watch/2" });
    expect(adapter.getTitle()).toBeNull();
  });
});

describe("NetflixPageBridge", () => {
  function responder(win: Window, reply: (id: string, action: string) => object | null) {
    win.addEventListener(PAGE_REQUEST_EVENT, (event) => {
      const request = parsePageRequest((event as CustomEvent<unknown>).detail);
      if (!request) return;
      const response = reply(request.id, request.action);
      if (response)
        win.dispatchEvent(
          new (win as unknown as typeof globalThis).CustomEvent(PAGE_RESPONSE_EVENT, {
            detail: JSON.stringify(response),
          }),
        );
    });
  }

  it("resolves when the page world confirms", async () => {
    const win = new JSDOM("").window as unknown as Window;
    responder(win, (id) => ({ id, ok: true }));
    await expect(new NetflixPageBridge(win).call("seek", 5_000)).resolves.toBeUndefined();
  });

  it("rejects with 'unavailable' when the player interface is missing or silent", async () => {
    const win = new JSDOM("").window as unknown as Window;
    responder(win, (id) => ({ id, ok: false, error: "Netflix player interface not found" }));
    await expect(new NetflixPageBridge(win).call("seek", 1)).rejects.toMatchObject({
      code: "unavailable",
    });

    const silent = new JSDOM("").window as unknown as Window;
    await expect(new NetflixPageBridge(silent).call("probe", undefined, 50)).rejects.toMatchObject({
      code: "unavailable",
    });
  });

  it("ignores responses for other requests", async () => {
    const win = new JSDOM("").window as unknown as Window;
    responder(win, () => ({ id: "someone-else", ok: true }));
    await expect(new NetflixPageBridge(win).call("probe", undefined, 50)).rejects.toMatchObject({
      code: "unavailable",
    });
  });
});
