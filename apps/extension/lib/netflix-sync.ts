import {
  SyncController,
  type CommandOutcome,
  type SyncStatus,
  type SyncTransport,
} from "@together/shared/sync-controller";
import { NetflixAdapter } from "@/adapters/netflix.adapter";
import {
  INACTIVE_CONTEXT,
  commandOutcomeSchema,
  netflixContextSchema,
  netflixMessageSchema,
  type NetflixContext,
  type NetflixMessage,
  type NetflixTabStatus,
} from "./messages";
import { safeWatchUrl } from "./netflix";
import { listen, notify, request } from "./runtime";

/** Glue between the Netflix page, the shared SyncController and the background worker. */
export class NetflixSync {
  private readonly adapter = new NetflixAdapter();
  private controller: SyncController | null = null;
  private context: NetflixContext = INACTIVE_CONTEXT;
  private unlisten: (() => void) | null = null;
  private unsubscribeAdapter: (() => void) | null = null;
  private lastStatusKey = "";
  private statusTimer: ReturnType<typeof setInterval> | null = null;

  async start(): Promise<void> {
    await this.adapter.initialize();
    this.unsubscribeAdapter = this.adapter.subscribe(() => this.reportTabStatus());
    this.unlisten = listen("netflix", netflixMessageSchema, (message) => this.onMessage(message));
    this.statusTimer = setInterval(() => this.reportTabStatus(), 5_000);
    try {
      const context = netflixContextSchema.parse(
        await request("background", { type: "netflix:hello" }),
      );
      this.applyContext(context);
    } catch (error) {
      console.warn("[together] extension background unavailable", error);
    }
    this.reportTabStatus(true);
  }

  stop(): void {
    this.controller?.stop();
    this.controller = null;
    this.unlisten?.();
    this.unsubscribeAdapter?.();
    if (this.statusTimer) clearInterval(this.statusTimer);
    this.adapter.destroy();
  }

  refresh(): void {
    this.adapter.refresh();
  }

  private onMessage(message: NetflixMessage): void {
    if (message.type === "context") {
      this.applyContext(message.context);
    } else if (this.controller) {
      if (message.force) this.controller.forceResync(message.state);
      else this.controller.applyRemoteState(message.state, { commandId: message.commandId });
    }
  }

  private applyContext(context: NetflixContext): void {
    this.context = context;
    if (context.active && !this.controller) {
      this.controller = new SyncController({
        adapter: this.adapter,
        transport: this.transport(),
        autoSync: context.autoSync,
        canControl: () => this.context.canControl,
        navigate: (_mediaId, mediaUrl) => {
          const url = safeWatchUrl(mediaUrl);
          if (url && url !== location.href) location.assign(url);
        },
        onStatus: () => this.reportTabStatus(),
      });
      this.controller.start();
    } else if (!context.active && this.controller) {
      this.controller.stop();
      this.controller = null;
    }
    if (this.controller) {
      this.controller.setAutoSync(context.autoSync);
      if (context.playback) this.controller.applyRemoteState(context.playback);
    }
    this.reportTabStatus(true);
  }

  private transport(): SyncTransport {
    return {
      sendCommand: async (command): Promise<CommandOutcome> => {
        try {
          return commandOutcomeSchema.parse(
            await request("background", { type: "netflix:command", command }),
          );
        } catch {
          return { ok: false, code: "DISCONNECTED", state: null };
        }
      },
      reportStatus: (status) => notify("background", { type: "netflix:ready", status }),
      reportBuffering: (buffering, mediaId) =>
        notify("background", { type: "netflix:buffering", buffering, mediaId }),
      serverNow: () => Date.now() + this.context.clockOffsetMs,
    };
  }

  private reportTabStatus(force = false): void {
    const sync: SyncStatus | null = this.controller?.getStatus() ?? null;
    const status: NetflixTabStatus = {
      available: this.adapter.isAvailable(),
      mediaId: this.adapter.getMediaId(),
      title: this.adapter.getTitle(),
      sync: sync && { ...sync, driftMs: sync.driftMs === null ? null : Math.round(sync.driftMs) },
    };
    const key = JSON.stringify(status);
    if (!force && key === this.lastStatusKey) return;
    this.lastStatusKey = key;
    notify("background", { type: "netflix:status", status });
  }
}
