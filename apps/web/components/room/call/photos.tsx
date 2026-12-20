"use client";

import { Button } from "@vibe/ui/components/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@vibe/ui/components/dialog";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@vibe/ui/components/tabs";
import { cn } from "@vibe/ui/lib/utils";
import { CameraIcon, DownloadIcon, LoaderCircleIcon, XIcon } from "lucide-react";
import { useState } from "react";
import { PHOTO_LOOK_NAMES, type PhotoLook } from "@/lib/call-photos";
import { takeCallPhoto } from "@/services/call-service";
import { useCallStore } from "@/stores/call-store";
import { shotFileName, shotUrl, usePhotoStore, type CallShot } from "@/stores/photo-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";
import { Hint } from "./hint";

/**
 * Takes a photo of someone in the call with their own camera (`takeCallPhoto`). Shown only when
 * that can work: they're connected peer to peer, allow photos and have their camera on.
 */
export function SnapButton({ id, className }: { id: string; className?: string }) {
  const name = useParticipantStore(
    (s) => s.participants.find((p) => p.id === id)?.displayName ?? "Someone",
  );
  const available = useCallStore((s) => {
    const peer = s.peers.find((p) => p.participantId === id);
    return peer?.photos === true && peer.state === "connected";
  });
  const camera = useRoomStore(
    (s) => s.room?.call.members.find((m) => m.participantId === id)?.video === true,
  );
  const taking = usePhotoStore((s) =>
    s.shots.some((shot) => shot.participantId === id && shot.status === "taking"),
  );
  if (!available || !camera) return null;
  const label = `Take a photo of ${name}`;
  return (
    <Hint label={label}>
      <Button
        variant="overlay"
        size="icon-sm"
        className={className}
        aria-label={label}
        disabled={taking}
        onClick={(event) => {
          // Not the tile's own click (showing them big).
          event.stopPropagation();
          void takeCallPhoto(id);
        }}
        onDoubleClick={(event) => event.stopPropagation()}
        data-testid="tile-photo"
      >
        {taking ? <LoaderCircleIcon className="animate-spin" /> : <CameraIcon />}
      </Button>
    </Hint>
  );
}

/** A shutter flash over someone's tile when this tab takes a photo of them. */
export function ShutterFlash({ id }: { id: string }) {
  const flash = usePhotoStore((s) => s.flashes[id]);
  if (!flash) return null;
  return (
    <span
      key={flash}
      className="pointer-events-none absolute inset-0 animate-out rounded-[inherit] bg-white duration-500 ease-out fade-out fill-mode-forwards"
      aria-hidden="true"
      data-testid="shutter-flash"
    />
  );
}

/** Tells this participant that someone just took a photo of them, as FaceTime does. */
export function PhotoNotice() {
  const notice = usePhotoStore((s) => s.snappedBy);
  if (!notice) return null;
  return (
    <div className="flex justify-center" role="status" data-testid="photo-notice">
      <span className="flex items-center gap-1.5 rounded-full bg-black/75 px-3 py-1.5 text-center text-xs text-white">
        <CameraIcon className="size-3.5 shrink-0" aria-hidden="true" />
        {notice.name} took a photo of you
      </span>
    </div>
  );
}

/**
 * The photos this tab took, newest first: open one to see it big and choose its look, save it or
 * discard it. They stay until then, also after the call ends (until leaving the room).
 */
export function PhotoTray({ className }: { className?: string }) {
  const shots = usePhotoStore((s) => s.shots);
  const [openId, setOpenId] = useState<string | null>(null);
  const open = shots.find((shot) => shot.id === openId && shot.status === "ready") ?? null;
  if (shots.length === 0) return null;
  return (
    <section
      aria-label="Photos you took"
      className={cn(
        "pointer-events-none z-20 flex max-h-[calc(100%-1.5rem)] w-40 flex-col gap-2 overflow-y-auto sm:w-48",
        className,
      )}
      data-testid="photo-tray"
    >
      {shots.map((shot) => (
        <ShotCard key={shot.id} shot={shot} onOpen={() => setOpenId(shot.id)} />
      ))}
      <PhotoDialog shot={open} onClose={() => setOpenId(null)} />
    </section>
  );
}

const NOTE =
  "pointer-events-auto rounded-xl bg-black/70 text-xs text-white shadow-xl backdrop-blur-md";

function ShotCard({ shot, onOpen }: { shot: CallShot; onOpen: () => void }) {
  const discard = usePhotoStore((s) => s.discard);
  if (shot.status === "taking") {
    return (
      <div
        className={cn(NOTE, "flex items-center gap-2 px-3 py-2")}
        role="status"
        data-testid="photo-taking"
      >
        <LoaderCircleIcon className="size-3.5 shrink-0 animate-spin" aria-hidden="true" />
        <span className="min-w-0">Taking a photo of {shot.name}…</span>
      </div>
    );
  }
  const url = shotUrl(shot);
  if (shot.status === "failed" || !url) {
    return (
      <div
        className={cn(NOTE, "flex items-start gap-1 py-2 pr-1 pl-3")}
        role="alert"
        data-testid="photo-error"
      >
        <span className="min-w-0 flex-1 py-0.5">{shot.error}</span>
        <button
          type="button"
          className="flex size-6 shrink-0 items-center justify-center rounded-full hover:bg-white/15 focus-visible:ring-2 focus-visible:ring-white/60 focus-visible:outline-none"
          aria-label="Dismiss"
          onClick={() => discard(shot.id)}
        >
          <XIcon className="size-3.5" />
        </button>
      </div>
    );
  }
  return (
    <figure
      className="pointer-events-auto relative shrink-0 animate-in overflow-hidden rounded-xl bg-black shadow-xl ring-1 ring-white/15 duration-300 fade-in zoom-in-95"
      data-testid="photo"
      data-width={shot.width}
      data-height={shot.height}
    >
      <button
        type="button"
        className="block w-full outline-none focus-visible:ring-2 focus-visible:ring-white/70 focus-visible:ring-inset"
        aria-label={`See the photo of ${shot.name}`}
        onClick={onOpen}
      >
        {/* A local blob: nothing for next/image to optimize. */}
        {/* eslint-disable-next-line @next/next/no-img-element */}
        <img
          src={url}
          alt={`Photo of ${shot.name}`}
          width={shot.width}
          height={shot.height}
          className="block h-auto w-full"
        />
      </button>
      <figcaption className="pointer-events-none absolute inset-x-0 bottom-0 flex items-end justify-between gap-1 bg-gradient-to-t from-black/75 to-transparent px-2 pt-6 pb-1.5 text-xs text-white">
        <span className="min-w-0 truncate pb-1">{shot.name}</span>
        <span className="pointer-events-auto flex shrink-0 gap-1">
          <Hint label="Save photo">
            <Button asChild variant="overlay" size="icon-sm" className="size-7">
              <a
                href={url}
                download={shotFileName(shot)}
                aria-label={`Save the photo of ${shot.name}`}
                data-testid="photo-save"
              >
                <DownloadIcon className="size-3.5" />
              </a>
            </Button>
          </Hint>
          <Hint label="Discard">
            <Button
              variant="overlay"
              size="icon-sm"
              className="size-7"
              aria-label={`Discard the photo of ${shot.name}`}
              onClick={() => discard(shot.id)}
              data-testid="photo-discard"
            >
              <XIcon className="size-3.5" />
            </Button>
          </Hint>
        </span>
      </figcaption>
    </figure>
  );
}

const LOOKS: PhotoLook[] = ["original", "enhanced", "smooth"];

const LOOK_NOTES: Record<PhotoLook, string> = {
  original: "as their camera took it",
  enhanced: "enhanced on your computer",
  smooth: "enhanced on your computer, with smoother skin",
};

function PhotoDialog({ shot, onClose }: { shot: CallShot | null; onClose: () => void }) {
  const discard = usePhotoStore((s) => s.discard);
  const setLook = usePhotoStore((s) => s.setLook);
  const url = shot && shotUrl(shot);
  return (
    <Dialog open={shot !== null} onOpenChange={(open) => !open && onClose()}>
      {shot && url && (
        <DialogContent className="max-w-4xl gap-3 p-3 sm:p-4" data-testid="photo-dialog">
          <DialogHeader className="pr-10 pl-1">
            <DialogTitle className="text-lg">Photo of {shot.name}</DialogTitle>
            <DialogDescription>
              {shot.width} × {shot.height}, {LOOK_NOTES[shot.look]}
            </DialogDescription>
          </DialogHeader>
          <Tabs
            value={shot.look}
            onValueChange={(look) => setLook(shot.id, look as PhotoLook)}
            className="gap-3"
          >
            {(shot.looks ? LOOKS : (["original"] as const)).map((look) => (
              <TabsContent key={look} value={look}>
                {/* eslint-disable-next-line @next/next/no-img-element */}
                <img
                  src={look === "original" || !shot.looks ? shot.url! : shot.looks[look]}
                  alt={`Photo of ${shot.name}`}
                  width={shot.width}
                  height={shot.height}
                  className="max-h-[70dvh] w-full rounded-2xl bg-black object-contain"
                />
              </TabsContent>
            ))}
            <DialogFooter className="sm:items-center">
              {shot.looks && (
                // Stacked on phones (in reverse): right under the photo.
                <TabsList
                  aria-label="Look"
                  className="order-last self-center sm:order-none sm:mr-auto"
                >
                  {LOOKS.map((look) => (
                    <TabsTrigger key={look} value={look} data-testid={`photo-look-${look}`}>
                      {PHOTO_LOOK_NAMES[look]}
                    </TabsTrigger>
                  ))}
                </TabsList>
              )}
              <Button
                variant="ghost"
                onClick={() => {
                  discard(shot.id);
                  onClose();
                }}
              >
                Discard
              </Button>
              <Button asChild>
                <a href={url} download={shotFileName(shot)} data-testid="photo-dialog-save">
                  <DownloadIcon /> Save photo
                </a>
              </Button>
            </DialogFooter>
          </Tabs>
        </DialogContent>
      )}
    </Dialog>
  );
}
