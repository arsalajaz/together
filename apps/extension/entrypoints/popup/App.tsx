import { pairingCodeSchema, type Participant, type RoomState } from "@vibe/shared";
import { Badge } from "@vibe/ui/components/badge";
import { Button } from "@vibe/ui/components/button";
import { Input } from "@vibe/ui/components/input";
import { Label } from "@vibe/ui/components/label";
import { Switch } from "@vibe/ui/components/switch";
import { cn } from "@vibe/ui/lib/utils";
import {
  CheckIcon,
  CopyIcon,
  CrownIcon,
  ExternalLinkIcon,
  LoaderCircleIcon,
  LogOutIcon,
  MonitorUpIcon,
  PuzzleIcon,
  RefreshCwIcon,
  TvIcon,
  UnplugIcon,
} from "lucide-react";
import { useEffect, useState, type FormEvent, type ReactNode } from "react";
import { WEB_URL, roomUrl } from "@/lib/config";
import type { NetflixTabStatus, OffscreenState, PopupState } from "@/lib/messages";
import { isNetflixUrl } from "@/lib/netflix";
import { loadDisplayName, saveDisplayName } from "@/lib/storage";
import { usePopupState, type ActiveTab } from "./use-popup-state";

type Run = (label: string, message: unknown) => Promise<unknown>;

export function App() {
  const { state, tab, error, busy, run } = usePopupState();
  const session = state?.session;
  const inRoom = !!session?.roomId && !!session.room;

  return (
    <div className="flex flex-col gap-4 bg-background p-4 text-foreground">
      <header className="flex items-center justify-between">
        <a
          href={WEB_URL}
          target="_blank"
          rel="noreferrer"
          className="flex items-center gap-2 font-semibold"
        >
          <svg viewBox="0 0 32 32" className="size-6" aria-hidden="true">
            <defs>
              <linearGradient id="vibe-popup-tile" x1="0" y1="0" x2="1" y2="1">
                <stop offset="0" stopColor="#4aa3ff" />
                <stop offset="1" stopColor="#0066e0" />
              </linearGradient>
            </defs>
            <rect width="32" height="32" rx="9" fill="url(#vibe-popup-tile)" />
            <path
              d="M12.6 10.4c0-1.06 1.16-1.72 2.07-1.17l8.1 4.9c.88.53.88 1.81 0 2.34l-8.1 4.9c-.91.55-2.07-.11-2.07-1.17z"
              fill="#fff"
            />
          </svg>
          Vibe
        </a>
        <ConnectionBadge session={session ?? null} />
      </header>

      {!state ? (
        <div className="flex items-center gap-2 text-sm text-muted-foreground">
          <LoaderCircleIcon className="size-4 animate-spin" /> Loading…
        </div>
      ) : inRoom && session.room ? (
        <RoomView state={state} room={session.room} tab={tab} busy={busy} run={run} />
      ) : (
        <StartView tab={tab} busy={busy} run={run} reconnecting={!!session?.roomId} />
      )}

      {(error ?? session?.error) && (
        <p className="rounded-md bg-destructive/10 px-3 py-2 text-xs text-destructive" role="alert">
          {error ?? session?.error}
        </p>
      )}
    </div>
  );
}

function ConnectionBadge({ session }: { session: OffscreenState | null }) {
  if (!session?.roomId) return <Badge variant="secondary">Not in a room</Badge>;
  if (session.connection === "connected") return <Badge variant="success">Connected</Badge>;
  if (session.connection === "connecting") return <Badge variant="warning">Connecting…</Badge>;
  return <Badge variant="destructive">Offline</Badge>;
}

function StartView({
  tab,
  busy,
  run,
  reconnecting,
}: {
  tab: ActiveTab | null;
  busy: string | null;
  run: Run;
  reconnecting: boolean;
}) {
  const [name, setName] = useState("");
  const [link, setLink] = useState("");
  const [code, setCode] = useState("");
  const complete = pairingCodeSchema.safeParse(code).success;
  const onNetflix = isNetflixUrl(tab?.url);

  useEffect(() => {
    void loadDisplayName().then((saved) => setName((current) => current || saved));
  }, []);

  async function create(event: FormEvent) {
    event.preventDefault();
    await saveDisplayName(name.trim());
    await run("create", {
      type: "popup:create-room",
      displayName: name.trim(),
      mode: onNetflix ? "netflix" : "screen",
    });
  }

  async function join(event: FormEvent) {
    event.preventDefault();
    const roomId = /([A-Za-z0-9_-]{22})(?:[/?#].*)?$/.exec(link.trim())?.[1];
    if (!roomId) return;
    await saveDisplayName(name.trim());
    await run("join", { type: "popup:join-room", roomId, displayName: name.trim() });
  }

  async function pair(event: FormEvent) {
    event.preventDefault();
    if (complete) await run("pair", { type: "popup:pair", code });
  }

  if (reconnecting) {
    return (
      <div className="flex items-center gap-2 text-sm text-muted-foreground">
        <LoaderCircleIcon className="size-4 animate-spin" /> Reconnecting to your room…
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col gap-1.5">
        <Label htmlFor="popup-name">Your name</Label>
        <Input
          id="popup-name"
          maxLength={32}
          value={name}
          onChange={(e) => setName(e.target.value)}
          placeholder="e.g. Sam"
        />
      </div>
      <form onSubmit={(e) => void create(e)}>
        <Button type="submit" className="w-full" disabled={!name.trim() || busy !== null}>
          {busy === "create" && <LoaderCircleIcon className="animate-spin" />}
          {onNetflix ? "Start a Netflix party" : "Create room"}
        </Button>
      </form>
      <form onSubmit={(e) => void join(e)} className="flex flex-col gap-1.5">
        <Label htmlFor="popup-link">Join with an invitation link</Label>
        <div className="flex gap-2">
          <Input
            id="popup-link"
            value={link}
            onChange={(e) => setLink(e.target.value)}
            placeholder={`${WEB_URL}/room/…`}
          />
          <Button
            type="submit"
            variant="secondary"
            disabled={!name.trim() || !link.trim() || busy !== null}
          >
            {busy === "join" && <LoaderCircleIcon className="animate-spin" />}
            Join
          </Button>
        </div>
      </form>
      <form onSubmit={(e) => void pair(e)} className="flex flex-col gap-1.5 border-t pt-4">
        <Label htmlFor="popup-code">In a room with the Vibe app?</Label>
        <div className="flex gap-2">
          <Input
            id="popup-code"
            value={code}
            onChange={(e) => setCode(e.target.value)}
            placeholder="XXXX-XXXX"
            className="font-mono uppercase placeholder:normal-case"
            autoComplete="off"
            spellCheck={false}
            maxLength={24}
            aria-describedby="popup-code-help"
          />
          <Button type="submit" variant="secondary" disabled={!complete || busy !== null}>
            {busy === "pair" && <LoaderCircleIcon className="animate-spin" />}
            Connect
          </Button>
        </div>
        <p id="popup-code-help" className="text-xs text-muted-foreground">
          Type the code the app shows you. You stay one person in the room.
        </p>
      </form>
      <Button variant="ghost" size="sm" asChild>
        <a href={WEB_URL} target="_blank" rel="noreferrer">
          <ExternalLinkIcon /> Open Vibe
        </a>
      </Button>
    </div>
  );
}

function RoomView({
  state,
  room,
  tab,
  busy,
  run,
}: {
  state: PopupState;
  room: RoomState;
  tab: ActiveTab | null;
  busy: string | null;
  run: Run;
}) {
  const session = state.session;
  const me = session.participantId;
  const owner = room.participants.find((p) => p.id === room.ownerId);
  const [copied, setCopied] = useState(false);

  async function copyInvite() {
    await navigator.clipboard.writeText(roomUrl(room.id));
    setCopied(true);
    setTimeout(() => setCopied(false), 1_500);
  }

  return (
    <div className="flex flex-col gap-4">
      <section className="flex items-center justify-between gap-2">
        <div className="min-w-0">
          <p className="truncate text-sm font-medium">
            {owner ? `${owner.displayName}’s room` : "Watch room"}
          </p>
          <p className="flex items-center gap-1 text-xs text-muted-foreground">
            {room.mode === "netflix" ? (
              <TvIcon className="size-3" />
            ) : (
              <MonitorUpIcon className="size-3" />
            )}
            {room.mode === "netflix" ? "Netflix" : "Screen sharing"}
          </p>
        </div>
        <Button size="sm" variant="secondary" onClick={() => void copyInvite()}>
          {copied ? <CheckIcon /> : <CopyIcon />} {copied ? "Copied" : "Invite link"}
        </Button>
      </section>

      <section aria-label="Participants">
        <ul className="flex flex-col gap-1">
          {room.participants.map((p) => (
            <ParticipantRow
              key={p.id}
              participant={p}
              self={p.id === me}
              owner={p.id === room.ownerId}
            />
          ))}
        </ul>
      </section>

      {room.mode === "netflix" ? (
        <NetflixSection
          netflix={state.netflix}
          tabOpen={state.netflixTabOpen}
          room={room}
          busy={busy}
          run={run}
        />
      ) : (
        <ShareSection state={state} room={room} tab={tab} busy={busy} run={run} />
      )}

      <footer className="flex items-center gap-2">
        {session.paired ? (
          <p className="flex-1 text-xs text-muted-foreground" data-testid="popup-paired">
            Connected to the Vibe app
          </p>
        ) : (
          <Button
            variant="secondary"
            size="sm"
            className="flex-1"
            onClick={() => void run("open", { type: "popup:open-web" })}
          >
            <ExternalLinkIcon /> Open web app
          </Button>
        )}
        <Button
          variant="ghost"
          size="sm"
          onClick={() => void run("leave", { type: "popup:leave" })}
          disabled={busy !== null}
        >
          {session.paired ? <UnplugIcon /> : <LogOutIcon />}{" "}
          {session.paired ? "Disconnect" : "Leave"}
        </Button>
      </footer>
    </div>
  );
}

function ParticipantRow({
  participant,
  self,
  owner,
}: {
  participant: Participant;
  self: boolean;
  owner: boolean;
}) {
  const connected = participant.status === "connected";
  return (
    <li className="flex items-center gap-2 text-sm">
      <span
        className={cn(
          "size-2 shrink-0 rounded-full",
          connected ? "bg-success" : "bg-muted-foreground",
        )}
        aria-hidden="true"
      />
      <span className="truncate">{participant.displayName}</span>
      {self && <span className="text-xs text-muted-foreground">(you)</span>}
      {owner && <CrownIcon className="size-3.5 shrink-0 text-warning" aria-label="Room owner" />}
      {participant.clients.includes("extension") && (
        <PuzzleIcon
          className="size-3.5 shrink-0 text-muted-foreground"
          aria-label="Extension connected"
        />
      )}
      {!connected && <span className="ml-auto text-xs text-muted-foreground">reconnecting</span>}
    </li>
  );
}

const PHASE_LABELS: Record<string, string> = {
  idle: "Waiting for the room",
  unavailable: "Player not ready",
  navigating: "Opening the room’s title…",
  "waiting-media": "Start a title to sync it",
  syncing: "Syncing…",
  synced: "In sync",
  drifting: "Correcting drift…",
  buffering: "Buffering…",
  blocked: "Click play on Netflix to allow playback",
};

function NetflixSection({
  netflix,
  tabOpen,
  room,
  busy,
  run,
}: {
  netflix: NetflixTabStatus | null;
  tabOpen: boolean;
  room: RoomState;
  busy: string | null;
  run: Run;
}) {
  const phase = netflix?.sync?.phase ?? null;
  return (
    <Section title="Netflix">
      {!tabOpen ? (
        <>
          <p className="text-xs text-muted-foreground">
            {room.playback.mediaId
              ? "Open Netflix to join the room’s title."
              : "Open Netflix and start a title; everyone follows."}
          </p>
          <Button size="sm" onClick={() => void run("netflix", { type: "popup:open-netflix" })}>
            <TvIcon /> Open Netflix
          </Button>
        </>
      ) : (
        <>
          <p className="truncate text-sm">{netflix?.title ?? room.playback.title ?? "Netflix"}</p>
          <p className="text-xs text-muted-foreground">
            {phase
              ? (PHASE_LABELS[phase] ?? phase)
              : netflix?.available
                ? "Player ready"
                : "Waiting for the Netflix player…"}
            {netflix?.sync?.driftMs != null &&
              phase === "synced" &&
              ` · ${netflix.sync.driftMs > 0 ? "+" : ""}${netflix.sync.driftMs} ms`}
          </p>
          {netflix?.sync?.controlDenied && room.settings.hostOnlyControls && (
            <p className="text-xs text-warning">
              Only the room owner controls playback in this room.
            </p>
          )}
          {netflix?.sync?.lastError && (
            <p className="text-xs text-warning">{netflix.sync.lastError}</p>
          )}
          <Button
            size="sm"
            variant="secondary"
            onClick={() => void run("resync", { type: "popup:resync" })}
            disabled={busy !== null || !room.playback.mediaId}
          >
            <RefreshCwIcon /> Resync everyone
          </Button>
        </>
      )}
    </Section>
  );
}

function ShareSection({
  state,
  room,
  tab,
  busy,
  run,
}: {
  state: PopupState;
  room: RoomState;
  tab: ActiveTab | null;
  busy: string | null;
  run: Run;
}) {
  const [audio, setAudio] = useState(true);
  const sharing = state.session.sharing;
  const me = state.session.participantId;
  const otherPresenter =
    room.screen.status === "live" &&
    !(room.screen.presenterId === me && room.screen.presenterClient === "extension");
  const presenterName =
    room.participants.find((p) => p.id === room.screen.presenterId)?.displayName ?? "Someone";

  if (sharing.active || sharing.starting) {
    return (
      <Section title="Sharing">
        <p className="text-sm">
          {sharing.starting
            ? "Starting…"
            : `Sharing ${state.sharingTabId === tab?.id ? "this tab" : "a tab"} with ${sharing.viewers} ${sharing.viewers === 1 ? "viewer" : "viewers"}`}
        </p>
        {!sharing.starting && !sharing.hasAudio && (
          <p className="text-xs text-muted-foreground">No audio is being shared.</p>
        )}
        <Button
          size="sm"
          variant="destructive"
          onClick={() => void run("stop", { type: "popup:stop-share" })}
          disabled={busy !== null}
        >
          Stop sharing
        </Button>
      </Section>
    );
  }

  return (
    <Section title="Share this tab">
      {otherPresenter ? (
        <p className="text-xs text-muted-foreground">
          {room.screen.presenterId === me
            ? `You’re sharing from the ${state.session.paired ? "Vibe" : "web"} app.`
            : `${presenterName} is presenting.`}
        </p>
      ) : (
        <>
          <div className="flex items-center justify-between">
            <Label htmlFor="popup-audio" className="text-xs font-normal">
              Include tab audio
            </Label>
            <Switch id="popup-audio" checked={audio} onCheckedChange={setAudio} />
          </div>
          <Button
            size="sm"
            onClick={() =>
              tab && void run("share", { type: "popup:share-tab", tabId: tab.id, audio })
            }
            disabled={!tab || busy !== null}
          >
            {busy === "share" ? <LoaderCircleIcon className="animate-spin" /> : <MonitorUpIcon />}{" "}
            Share this tab
          </Button>
          <p className="text-xs text-muted-foreground">
            Protected video (such as Netflix) appears black when shared. Use the room’s Netflix mode
            instead.
          </p>
        </>
      )}
    </Section>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-2 rounded-lg border p-3">
      <h2 className="text-xs font-semibold tracking-wide text-muted-foreground uppercase">
        {title}
      </h2>
      {children}
    </section>
  );
}
