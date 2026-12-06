import { NetflixSync } from "@/lib/netflix-sync";

/**
 * Netflix integration (isolated world): watches the player, and while the room is in Netflix
 * mode runs the shared SyncController against it. Nothing here reads Netflix credentials,
 * cookies or media data.
 */
export default defineContentScript({
  matches: ["https://www.netflix.com/*"],
  runAt: "document_idle",
  main(ctx) {
    const sync = new NetflixSync();
    void sync.start();

    // Netflix is a single-page app: re-resolve the player on navigation and DOM changes.
    ctx.addEventListener(window, "wxt:locationchange", () => sync.refresh());
    let scheduled = false;
    const observer = new MutationObserver(() => {
      if (scheduled) return;
      scheduled = true;
      ctx.setTimeout(() => {
        scheduled = false;
        sync.refresh();
      }, 250);
    });
    observer.observe(document.documentElement, { childList: true, subtree: true });
    ctx.addEventListener(document, "fullscreenchange", () => sync.refresh());

    ctx.onInvalidated(() => {
      observer.disconnect();
      sync.stop();
    });
  },
});
