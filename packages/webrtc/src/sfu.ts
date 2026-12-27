import { PAUSED } from "./call-quality";
import type { LiveKitAccess } from "@vibe/shared";
import type * as LiveKitModule from "livekit-client";
import type {
  LocalAudioTrack,
  LocalVideoTrack,
  RemoteAudioTrack,
  RemoteParticipant,
  Room,
  RoomOptions,
} from "livekit-client";

type LiveKit = typeof LiveKitModule;

let liveKitModule: Promise<LiveKit> | null = null;

/** LiveKit's client is only downloaded once a call actually moves to LiveKit. */
function loadLiveKit(): Promise<LiveKit> {
  liveKitModule ??= import("livekit-client").then((lk) => {
    lk.setLogLevel("warn");
    return lk;
  });
  return liveKitModule;
}

export type SfuLinkState = "connecting" | "connected" | "reconnecting" | "closed";

/** What this member sends. The link publishes its own copies of these tracks (see `SfuLink`). */
export interface SfuLocalMedia {
  /** The call's outgoing microphone (the noise reducer's output while it runs). */
  microphone: MediaStreamTrack | null;
  microphoneEnabled: boolean;
  camera: MediaStreamTrack | null;
  /** False while the network pauses video: the camera stays published and muted, so it
   * resumes without a new publication. */
  cameraEnabled: boolean;
}

export interface SfuRemote {
  /** Subscribed microphone and camera. A new object whenever its tracks change. */
  stream: MediaStream | null;
  /** How many of its tracks are subscribed. */
  tracks: number;
}

export interface SfuLinkOptions {
  /** Creates the worker that encrypts and decrypts media. Needed when the call uses E2EE. */
  createE2eeWorker?: () => Worker;
  /** Someone joined or left, a track arrived or went, or the connection changed. */
  onChange: () => void;
  /** The connection is gone for good after it was up (LiveKit gave up reconnecting, or removed us). */
  onClosed: (error: unknown) => void;
  logger?: Pick<Console, "debug" | "warn">;
}

type Kind = "audio" | "video";

interface Published {
  /** The call's track this publication copies. */
  source: MediaStreamTrack | null;
  track: LocalAudioTrack | LocalVideoTrack | null;
}

/**
 * One member's connection to the call's LiveKit room (an SFU): it publishes the microphone and
 * camera once, and receives everyone else's, however many people are in the call.
 *
 * It publishes **copies** (`MediaStreamTrack.clone()`) of the call's tracks. LiveKit sets
 * `enabled` on the tracks it is given and stops them when they are unpublished; with copies, none
 * of that reaches the tracks the mesh connections and the self view use, so both transports can
 * run at once while the call moves between them. Muting, and a network pause of the camera, go
 * through LiveKit's own mute.
 */
export class SfuLink {
  private stateValue: SfuLinkState = "connecting";
  private room: Room | null = null;
  private lk: LiveKit | null = null;
  private desired: SfuLocalMedia = {
    microphone: null,
    microphoneEnabled: false,
    camera: null,
    cameraEnabled: true,
  };
  private readonly published: Record<Kind, Published> = {
    audio: { source: null, track: null },
    video: { source: null, track: null },
  };
  /** Every copy made, so that closing stops them all (a live copy keeps the camera light on). */
  private readonly copies = new Set<MediaStreamTrack>();
  private readonly limits = new Map<string, number>();
  private readonly remotes = new Map<string, { tracks: MediaStreamTrack[]; stream: MediaStream }>();
  /** Local publication changes run one at a time, each bringing LiveKit in line with `desired`. */
  private ops: Promise<void> = Promise.resolve();
  private closed = false;

  constructor(private readonly options: SfuLinkOptions) {}

  get state(): SfuLinkState {
    return this.stateValue;
  }

  get voicePublished(): boolean {
    return !this.desired.microphoneEnabled || !!this.published.audio.track;
  }

  /** Connects and publishes. Rejects if it cannot connect (the link is then unusable). */
  async connect(access: LiveKitAccess): Promise<void> {
    const lk = await loadLiveKit();
    if (this.closed) return;
    this.lk = lk;

    let encryption: RoomOptions["encryption"];
    if (access.e2eeKey) {
      if (!lk.isE2EESupported()) {
        throw new Error("This browser can’t join an end-to-end encrypted call.");
      }
      if (!this.options.createE2eeWorker) {
        throw new Error("End-to-end encryption isn’t available here.");
      }
      const keyProvider = new lk.ExternalE2EEKeyProvider();
      await keyProvider.setKey(access.e2eeKey);
      encryption = { keyProvider, worker: this.options.createE2eeWorker() };
    }

    const room = new lk.Room({
      // Adaptive stream sizes video to the elements a track is attached to with `track.attach()`.
      // The app shows streams in its own elements, which adaptive stream would see as hidden.
      adaptiveStream: false,
      // Stops sending simulcast layers nobody watches.
      dynacast: true,
      publishDefaults: {
        audioPreset: lk.AudioPresets.speech,
        dtx: true,
        red: true,
        simulcast: true,
        videoSimulcastLayers: [lk.VideoPresets.h180, lk.VideoPresets.h360],
      },
      encryption,
    });
    this.room = room;
    this.bind(room, lk);
    if (encryption) await room.setE2EEEnabled(true);
    await room.connect(access.url, access.token);
    if (this.closed) {
      await room.disconnect(true);
      return;
    }
    this.stateValue = "connected";
    for (const participant of room.remoteParticipants.values()) this.refresh(participant);
    this.options.onChange();
    await this.update(this.desired);
  }

  /** What to send. Resolves once LiveKit sends it (or failed to, which is logged). */
  update(media: SfuLocalMedia): Promise<void> {
    this.desired = media;
    this.ops = this.ops
      .then(() => this.reconcile())
      .catch((error: unknown) => {
        this.options.logger?.warn("[vibe] could not update what the call server receives", error);
      });
    return this.ops;
  }

  /** A remote member, by Vibe participant id (their LiveKit identity), or null if not connected. */
  remote(participantId: string): SfuRemote | null {
    if (!this.room?.remoteParticipants.has(participantId)) return null;
    const entry = this.remotes.get(participantId);
    return { stream: entry?.stream ?? null, tracks: entry?.tracks.length ?? 0 };
  }

  /** Subscriber demand drives Dynacast. Never override its publisher layer selection. */
  setVideoLimit(id: string, level: number) {
    this.limits.set(id, level);
    this.applySubscription(id);
  }

  private applySubscription(id: string) {
    const lk = this.lk;
    const participant = this.room?.remoteParticipants.get(id);
    if (!lk || !participant) return;
    const publication = participant.getTrackPublication(lk.Track.Source.Camera);
    if (!publication?.isSubscribed) return;
    const level = this.limits.get(id) ?? 0;
    const quality = lk.VideoQuality;
    if (level < PAUSED) {
      publication.setVideoQuality(
        level >= 3 ? quality.LOW : level >= 2 ? quality.MEDIUM : quality.HIGH,
      );
    }
    publication.setEnabled(level < PAUSED);
  }

  audioReceiver(id: string) {
    if (!this.lk) return;
    return this.room?.remoteParticipants
      .get(id)
      ?.getTrackPublication(this.lk.Track.Source.Microphone)?.track?.receiver;
  }

  async stats(id?: string) {
    const tracks = id
      ? Array.from(
          this.room?.remoteParticipants.get(id)?.trackPublications.values() ?? [],
          (pub) => pub.track,
        )
      : [this.published.audio.track, this.published.video.track];
    return Promise.all(tracks.map((track) => track?.getRTCStatsReport().catch(() => undefined)));
  }

  /** A remote member's voice level, 0 to 1. */
  audioLevel(participantId: string): number {
    const participant = this.room?.remoteParticipants.get(participantId);
    if (!participant || !this.lk) return 0;
    const publication = participant.getTrackPublication(this.lk.Track.Source.Microphone);
    const track = publication?.track as RemoteAudioTrack | undefined;
    const [source] = track?.receiver?.getSynchronizationSources?.() ?? [];
    return source?.audioLevel ?? participant.audioLevel ?? 0;
  }

  close(): void {
    if (this.closed) return;
    this.closed = true;
    this.stateValue = "closed";
    const room = this.room;
    this.room = null;
    this.remotes.clear();
    void room?.disconnect(true).catch(() => undefined);
    for (const copy of this.copies) copy.stop();
    this.copies.clear();
  }

  // -------------------------------------------------------------------------

  private bind(room: Room, lk: LiveKit): void {
    const { RoomEvent } = lk;
    const refresh = (participant: RemoteParticipant) => this.refresh(participant);
    room
      .on(RoomEvent.ParticipantConnected, refresh)
      .on(RoomEvent.TrackSubscribed, (_track, _publication, participant) => refresh(participant))
      .on(RoomEvent.TrackUnsubscribed, (_track, _publication, participant) => refresh(participant))
      // While `TrackUnsubscribed` is reported, LiveKit still lists the track. When a member turns
      // the camera off and on, the new one can be here before that, and this puts the old one out.
      .on(RoomEvent.TrackUnpublished, (_publication, participant) => refresh(participant))
      .on(RoomEvent.ParticipantDisconnected, (participant) => {
        this.remotes.delete(participant.identity);
        this.limits.delete(participant.identity);
        this.changed();
      })
      .on(RoomEvent.Reconnecting, () => {
        if (this.stateValue === "connecting") return;
        this.stateValue = "reconnecting";
        this.changed();
      })
      .on(RoomEvent.Reconnected, () => {
        this.stateValue = "connected";
        this.changed();
        void this.update(this.desired);
      })
      .on(RoomEvent.Disconnected, (reason) => {
        // While connecting, `connect()` rejects instead.
        if (this.closed || this.stateValue === "connecting") return;
        this.close();
        this.options.onClosed(
          new Error(`Disconnected from the call server (${reason ?? "unknown"}).`),
        );
      })
      .on(RoomEvent.TrackSubscriptionFailed, (_sid, participant) => {
        this.options.logger?.warn("[vibe] could not receive a track from", participant?.identity);
      })
      .on(RoomEvent.EncryptionError, (error) => {
        this.options.logger?.warn("[vibe] call encryption error", error);
      });
  }

  /** Rebuilds a remote member's stream from its subscribed microphone and camera. */
  private refresh(participant: RemoteParticipant): void {
    if (!this.lk || this.closed) return;
    this.applySubscription(participant.identity);
    const { Source } = this.lk.Track;
    const tracks: MediaStreamTrack[] = [];
    for (const publication of participant.trackPublications.values()) {
      if (publication.source !== Source.Microphone && publication.source !== Source.Camera)
        continue;
      const track = publication.isSubscribed ? publication.track?.mediaStreamTrack : undefined;
      if (track) tracks.push(track);
    }
    // Audio first, as in the mesh: a stable order makes "unchanged" easy to tell.
    tracks.sort((a, b) => (a.kind === b.kind ? 0 : a.kind === "audio" ? -1 : 1));
    const previous = this.remotes.get(participant.identity);
    const unchanged =
      previous?.tracks.length === tracks.length && previous.tracks.every((t, i) => t === tracks[i]);
    if (!unchanged) {
      if (tracks.length === 0) this.remotes.delete(participant.identity);
      // A new stream object, so media elements showing the old one pick up the change.
      else this.remotes.set(participant.identity, { tracks, stream: new MediaStream(tracks) });
    }
    this.changed();
  }

  private changed(): void {
    if (!this.closed) this.options.onChange();
  }

  private async reconcile(): Promise<void> {
    if (this.closed || !this.room || this.stateValue !== "connected") return;
    await this.reconcileTrack("audio", this.desired.microphone);
    await this.reconcileTrack("video", this.desired.camera);
    await this.reconcileMute("audio", this.desired.microphoneEnabled);
    await this.reconcileMute("video", this.desired.cameraEnabled);
  }

  private async reconcileMute(kind: Kind, enabled: boolean): Promise<void> {
    const track = this.published[kind].track;
    if (!track || this.closed) return;
    if (enabled && track.isMuted) await track.unmute();
    else if (!enabled && !track.isMuted) await track.mute();
  }

  private async reconcileTrack(kind: Kind, wanted: MediaStreamTrack | null): Promise<void> {
    const slot = this.published[kind];
    const live = wanted && wanted.readyState === "live" ? wanted : null;
    if (slot.source === live && (live === null || slot.track)) return;
    const participant = this.room!.localParticipant;

    if (!live) {
      const track = slot.track;
      slot.source = null;
      slot.track = null;
      if (track) {
        await participant.unpublishTrack(track, true);
        this.forget(track.mediaStreamTrack);
      }
      return;
    }

    const copy = live.clone();
    this.copies.add(copy);
    try {
      if (slot.track) {
        const previous = slot.track.mediaStreamTrack;
        await slot.track.replaceTrack(copy, true);
        this.forget(previous);
      } else {
        const { Source } = this.lk!.Track;
        const publication = await participant.publishTrack(copy, {
          source: kind === "audio" ? Source.Microphone : Source.Camera,
        });
        slot.track = (publication.track as LocalAudioTrack | LocalVideoTrack | undefined) ?? null;
      }
      slot.source = live;
    } catch (error) {
      this.forget(copy);
      throw error;
    }
    if (this.closed) this.forget(copy);
  }

  private forget(copy: MediaStreamTrack): void {
    copy.stop();
    this.copies.delete(copy);
  }
}
