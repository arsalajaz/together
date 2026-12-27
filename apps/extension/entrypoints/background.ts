import { DEFAULT_QUALITY_SETTINGS } from "@vibe/shared";
import type { PageRequest } from "@vibe/shared/extension-protocol";
import { browser, type Browser } from "wxt/browser";
import { WEB_ORIGIN, WEB_URL, roomUrl } from "@/lib/config";
import {
  EMPTY_OFFSCREEN_STATE,
  backgroundRequestSchema,
  type BackgroundRequest,
  type NetflixContext,
  type NetflixTabStatus,
  type OffscreenState,
  type PopupState,
} from "@/lib/messages";
import { isNetflixUrl, safeWatchUrl } from "@/lib/netflix";
import { errorText, isMissingReceiver, notify, notifyTab, request, serve } from "@/lib/runtime";
import { netflixContextFor, toExtensionStatus } from "@/lib/status";
import { loadPersisted, savePersisted } from "@/lib/storage";

/**
 * The service worker routes messages and manages the offscreen document. It may be suspended at
 * any time: everything it needs again is either persisted (storage.session) or re-reported by the
 * offscreen document and content scripts.
 */
export default defineBackground(() => {
  // In-memory caches, rebuilt after a restart.
  let session: OffscreenState = { ...EMPTY_OFFSCREEN_STATE };
  let netflixStatus: NetflixTabStatus | null = null;
  let lastContextKey = "";
  let creatingOffscreen: Promise<void> | null = null;

  const version = browser.runtime.getManifest().version;

  // ---------------------------------------------------------------------------
  // Offscreen document
  // ---------------------------------------------------------------------------

  async function hasOffscreen(): Promise<boolean> {
    return browser.offscreen.hasDocument();
  }

  async function ensureOffscreen(): Promise<void> {
    if (await hasOffscreen()) return;
    creatingOffscreen ??= browser.offscreen
      .createDocument({
        url: browser.runtime.getURL("/offscreen.html"),
        reasons: [browser.offscreen.Reason.USER_MEDIA, browser.offscreen.Reason.WEB_RTC],
        justification:
          "Keeps the watch-party connection, tab capture and WebRTC streaming running while the popup is closed.",
      })
      .finally(() => {
        creatingOffscreen = null;
      });
    await creatingOffscreen;
  }

  /** Requests the offscreen document, creating it first and waiting until it listens. */
  async function toOffscreen<T>(message: unknown): Promise<T> {
    await ensureOffscreen();
    for (let attempt = 0; ; attempt++) {
      try {
        return await request<T>("offscreen", message);
      } catch (error) {
        if (!isMissingReceiver(error) || attempt >= 40) throw error;
        await new Promise((resolve) => setTimeout(resolve, 50));
      }
    }
  }

  async function refreshSession(): Promise<OffscreenState> {
    if (!(await hasOffscreen())) return session;
    session = await toOffscreen<OffscreenState>({ type: "state:get" }).catch(() => session);
    return session;
  }

  // ---------------------------------------------------------------------------
  // Fan-out of state to the popup, the web app and the Netflix tab
  // ---------------------------------------------------------------------------

  async function popupState(): Promise<PopupState> {
    const persisted = await loadPersisted();
    return {
      session,
      netflix: netflixStatus,
      netflixTabOpen: persisted.netflixTabId !== null,
      sharingTabId: persisted.sharingTabId,
    };
  }

  async function broadcast(): Promise<void> {
    const persisted = await loadPersisted();
    notify("popup", { type: "state", state: await popupState() });
    const status = toExtensionStatus(
      version,
      session,
      netflixStatus,
      persisted.netflixTabId !== null,
    );
    await Promise.all(
      persisted.bridgeTabIds.map((tabId) => notifyTab(tabId, "bridge", { type: "status", status })),
    );
    if (persisted.netflixTabId !== null) await pushContext(persisted.netflixTabId, false);
  }

  async function pushContext(tabId: number, always: boolean): Promise<NetflixContext> {
    const persisted = await loadPersisted();
    const context = netflixContextFor(session, persisted.netflixTabId === tabId);
    const { playback: _playback, ...rest } = context;
    const key = JSON.stringify({ tabId, ...rest });
    if (always || key !== lastContextKey) {
      lastContextKey = key;
      await notifyTab(tabId, "netflix", { type: "context", context });
    }
    return context;
  }

  // ---------------------------------------------------------------------------
  // Session lifecycle
  // ---------------------------------------------------------------------------

  async function resume(roomId: string, sessionToken: string): Promise<void> {
    await savePersisted({ session: { roomId, sessionToken, paired: false } });
    await toOffscreen({ type: "session:resume", roomId, sessionToken, paired: false });
  }

  async function clearSession(): Promise<void> {
    await savePersisted({ session: null, sharingTabId: null });
  }

  async function openNetflix(mediaUrl: string | null): Promise<void> {
    const url = safeWatchUrl(mediaUrl);
    const persisted = await loadPersisted();
    const tabs = await browser.tabs.query({ url: "https://www.netflix.com/*" });
    const existing = tabs.find((tab) => tab.id === persisted.netflixTabId) ?? tabs[0];
    if (existing?.id !== undefined) {
      await browser.tabs.update(existing.id, {
        active: true,
        ...(url && existing.url !== url ? { url } : {}),
      });
      if (existing.windowId !== undefined)
        await browser.windows.update(existing.windowId, { focused: true });
      return;
    }
    await browser.tabs.create({ url: url ?? "https://www.netflix.com/browse" });
  }

  async function handleBridge(
    req: PageRequest,
    sender: Browser.runtime.MessageSender,
  ): Promise<unknown> {
    const tabId = sender.tab?.id;
    if (tabId !== undefined) {
      const persisted = await loadPersisted();
      if (!persisted.bridgeTabIds.includes(tabId))
        await savePersisted({ bridgeTabIds: [...persisted.bridgeTabIds, tabId].slice(-20) });
    }
    const persisted = await loadPersisted();
    // Somebody connected the extension to the Vibe app. A page neither takes it away from there
    // nor gets to see the session.
    if (persisted.session?.paired && req.type !== "ping") {
      if (req.type === "session:handoff" || req.type === "netflix:open")
        throw new Error("The extension is connected to the Vibe app.");
      return null;
    }
    switch (req.type) {
      case "ping":
        await refreshSession();
        return toExtensionStatus(version, session, netflixStatus, persisted.netflixTabId !== null);
      case "share:budget":
        return session.sharing.active && (await hasOffscreen()) ? toOffscreen(req) : null;
      case "session:handoff":
        if (
          persisted.session?.roomId === req.roomId &&
          persisted.session.sessionToken === req.sessionToken &&
          session.connection === "connected"
        ) {
          return null;
        }
        await resume(req.roomId, req.sessionToken);
        return null;
      case "session:get":
        return persisted.session?.roomId === req.roomId
          ? { roomId: persisted.session.roomId, sessionToken: persisted.session.sessionToken }
          : null;
      case "session:clear":
        if (persisted.session?.roomId === req.roomId) {
          await clearSession();
          if (await hasOffscreen()) await toOffscreen({ type: "session:disconnect" });
        }
        return null;
      case "netflix:open":
        await openNetflix(req.mediaUrl);
        return null;
    }
  }

  async function handle(
    message: BackgroundRequest,
    sender: Browser.runtime.MessageSender,
  ): Promise<unknown> {
    const senderTab = sender.tab?.id;
    switch (message.type) {
      // ----- popup -----
      case "popup:get-state":
        await refreshSession();
        return popupState();
      case "popup:create-room":
        return toOffscreen({
          type: "session:create",
          displayName: message.displayName,
          mode: message.mode,
        });
      case "popup:join-room":
        return toOffscreen({
          type: "session:join",
          roomId: message.roomId,
          displayName: message.displayName,
        });
      case "popup:pair":
        return toOffscreen({ type: "session:pair", code: message.code });
      case "popup:leave":
        await toOffscreen({ type: "session:leave" });
        await clearSession();
        return null;
      case "popup:share-tab": {
        // activeTab was granted when the user opened the popup on this tab.
        const streamId = await browser.tabCapture.getMediaStreamId({ targetTabId: message.tabId });
        await toOffscreen({
          type: "share:start",
          streamId,
          audio: message.audio,
          quality: DEFAULT_QUALITY_SETTINGS,
        });
        await savePersisted({ sharingTabId: message.tabId });
        return null;
      }
      case "popup:stop-share":
        await toOffscreen({ type: "share:stop" });
        await savePersisted({ sharingTabId: null });
        return null;
      case "popup:resync":
        return toOffscreen({ type: "room:resync" });
      case "popup:open-web":
        await browser.tabs.create({ url: session.roomId ? roomUrl(session.roomId) : WEB_URL });
        return null;
      case "popup:open-netflix":
        await openNetflix(session.room?.playback.mediaUrl ?? null);
        return null;

      // ----- web app bridge (trusted origin only) -----
      case "bridge:request": {
        const origin = sender.origin ?? (sender.url ? new URL(sender.url).origin : null);
        if (origin !== WEB_ORIGIN || senderTab === undefined) throw new Error("Untrusted origin");
        return handleBridge(message.request, sender);
      }

      // ----- Netflix content script -----
      case "netflix:hello": {
        if (senderTab === undefined) throw new Error("No tab");
        // The most recently loaded Netflix tab is the one synchronized with the room.
        await savePersisted({ netflixTabId: senderTab });
        await refreshSession();
        const context = await pushContext(senderTab, true);
        void broadcast();
        return context;
      }
      case "netflix:command": {
        const persisted = await loadPersisted();
        if (senderTab !== persisted.netflixTabId)
          return { ok: false, code: "FORBIDDEN", state: session.room?.playback ?? null };
        return toOffscreen({ type: "netflix:command", command: message.command });
      }
      case "netflix:ready":
      case "netflix:buffering": {
        const persisted = await loadPersisted();
        if (senderTab !== persisted.netflixTabId || !(await hasOffscreen())) return null;
        return toOffscreen(message);
      }
      case "netflix:status": {
        const persisted = await loadPersisted();
        if (senderTab !== persisted.netflixTabId) return null;
        netflixStatus = message.status;
        void broadcast();
        return null;
      }

      // ----- offscreen document -----
      case "offscreen:ready": {
        const persisted = await loadPersisted();
        return persisted.session;
      }
      case "offscreen:state":
        session = message.state;
        if (!session.sharing.active && !session.sharing.starting) {
          const persisted = await loadPersisted();
          if (persisted.sharingTabId !== null) await savePersisted({ sharingTabId: null });
        }
        void broadcast();
        return null;
      case "offscreen:playback": {
        const persisted = await loadPersisted();
        if (persisted.netflixTabId !== null) {
          await notifyTab(persisted.netflixTabId, "netflix", {
            type: "playback",
            state: message.state,
            commandId: message.origin?.commandId ?? null,
            force: message.force,
          });
        }
        return null;
      }
      case "offscreen:session":
        await savePersisted({
          session: {
            roomId: message.roomId,
            sessionToken: message.sessionToken,
            paired: message.paired,
          },
        });
        return null;
      case "offscreen:session-lost":
        await clearSession();
        void broadcast();
        return null;
    }
  }

  serve("background", backgroundRequestSchema, (message, sender) =>
    handle(message, sender).catch((error: unknown) => {
      console.warn("[vibe]", message.type, errorText(error));
      throw error;
    }),
  );

  // ---------------------------------------------------------------------------
  // Tab lifecycle
  // ---------------------------------------------------------------------------

  browser.tabs.onRemoved.addListener((tabId) => {
    void (async () => {
      const persisted = await loadPersisted();
      const patch: Partial<typeof persisted> = {};
      if (persisted.netflixTabId === tabId) {
        patch.netflixTabId = null;
        netflixStatus = null;
      }
      if (persisted.bridgeTabIds.includes(tabId))
        patch.bridgeTabIds = persisted.bridgeTabIds.filter((id) => id !== tabId);
      if (persisted.sharingTabId === tabId) {
        patch.sharingTabId = null;
        if (await hasOffscreen()) await toOffscreen({ type: "share:stop" }).catch(() => undefined);
      }
      if (Object.keys(patch).length > 0) {
        await savePersisted(patch);
        void broadcast();
      }
    })();
  });

  browser.tabs.onUpdated.addListener((tabId, change) => {
    if (!change.url) return;
    void (async () => {
      const persisted = await loadPersisted();
      if (persisted.netflixTabId === tabId && !isNetflixUrl(change.url)) {
        netflixStatus = null;
        await savePersisted({ netflixTabId: null });
        void broadcast();
      }
      if (persisted.bridgeTabIds.includes(tabId) && new URL(change.url!).origin !== WEB_ORIGIN) {
        await savePersisted({ bridgeTabIds: persisted.bridgeTabIds.filter((id) => id !== tabId) });
      }
    })();
  });

  // Restore the room connection after the worker (or the whole extension) restarted.
  void (async () => {
    const persisted = await loadPersisted();
    if (persisted.session && !(await hasOffscreen())) await ensureOffscreen();
  })().catch((error: unknown) => console.warn("[vibe] restore failed", errorText(error)));
});
