"use client";

import type { RoomSettingsPatch } from "@together/shared";
import { Button } from "@together/ui/components/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
  DialogTrigger,
} from "@together/ui/components/dialog";
import { Input } from "@together/ui/components/input";
import { Label } from "@together/ui/components/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@together/ui/components/select";
import { Separator } from "@together/ui/components/separator";
import { Switch } from "@together/ui/components/switch";
import { Tooltip } from "@together/ui/components/tooltip";
import { SettingsIcon } from "lucide-react";
import { useTheme } from "next-themes";
import { useState, type FormEvent, type ReactNode } from "react";
import { toast } from "sonner";
import { useIsOwner, useMe, useRoomClient } from "@/hooks/use-room";
import { errorMessage } from "@/lib/errors";
import { roomActions } from "@/services/room-service";
import { updateQuality } from "@/services/screen-share-service";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";
import { QualityPicker } from "./quality-picker";

function Row({
  id,
  label,
  hint,
  children,
}: {
  id: string;
  label: string;
  hint?: string;
  children: ReactNode;
}) {
  return (
    <div className="flex items-center justify-between gap-4">
      <div className="flex flex-col gap-0.5">
        <Label htmlFor={id}>{label}</Label>
        {hint && <p className="text-xs text-muted-foreground">{hint}</p>}
      </div>
      {children}
    </div>
  );
}

export function SettingsDialog() {
  return (
    <Dialog>
      <Tooltip content="Settings">
        <DialogTrigger asChild>
          <Button
            variant="ghost"
            size="icon-sm"
            aria-label="Settings"
            data-testid="settings-button"
          >
            <SettingsIcon />
          </Button>
        </DialogTrigger>
      </Tooltip>
      <DialogContent className="max-h-[90dvh] overflow-y-auto">
        <DialogHeader>
          <DialogTitle>Settings</DialogTitle>
          <DialogDescription>Your name, room options and display preferences.</DialogDescription>
        </DialogHeader>
        <NameForm />
        <Separator />
        <RoomSettingsSection />
        <Separator />
        <StreamingSection />
        <Separator />
        <PreferencesSection />
      </DialogContent>
    </Dialog>
  );
}

function NameForm() {
  const client = useRoomClient();
  const me = useMe();
  const [name, setName] = useState<string | null>(null);
  const value = name ?? me?.displayName ?? "";
  const changed = value.trim() !== "" && value.trim() !== me?.displayName;

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    try {
      await roomActions.rename(client, value.trim());
      setName(null);
      toast.success("Name updated");
    } catch (error) {
      toast.error(errorMessage(error));
    }
  }

  return (
    <form onSubmit={(e) => void onSubmit(e)} className="flex flex-col gap-2">
      <Label htmlFor="settings-name">Your name</Label>
      <div className="flex gap-2">
        <Input
          id="settings-name"
          maxLength={32}
          value={value}
          onChange={(e) => setName(e.target.value)}
          data-testid="settings-name"
        />
        <Button type="submit" variant="secondary" disabled={!changed}>
          Save
        </Button>
      </div>
    </form>
  );
}

function RoomSettingsSection() {
  const client = useRoomClient();
  const isOwner = useIsOwner();
  const room = useRoomStore((s) => s.room);
  const participantCount = useParticipantStore((s) => s.participants.length);
  if (!room) return null;
  const { settings } = room;

  async function run(action: () => Promise<unknown>) {
    try {
      await action();
    } catch (error) {
      toast.error(errorMessage(error));
    }
  }
  const update = (patch: RoomSettingsPatch) => run(() => roomActions.updateSettings(client, patch));

  const sizes = Array.from({ length: room.participantLimit - 1 }, (_, i) => i + 2);

  return (
    <section className="flex flex-col gap-4" aria-labelledby="room-settings-heading">
      <div className="flex flex-col gap-0.5">
        <h3 id="room-settings-heading" className="text-sm font-semibold">
          Room
        </h3>
        {!isOwner && (
          <p className="text-xs text-muted-foreground">Only the room owner can change these.</p>
        )}
      </div>
      <Row id="setting-max" label="Maximum people">
        <Select
          value={String(settings.maxParticipants)}
          onValueChange={(v) => void update({ maxParticipants: Number(v) })}
          disabled={!isOwner}
        >
          <SelectTrigger id="setting-max" className="w-24" data-testid="setting-max">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            {sizes.map((n) => (
              <SelectItem key={n} value={String(n)} disabled={n < participantCount}>
                {n}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
      </Row>
      <Row
        id="setting-lock"
        label="Lock room"
        hint="New people can’t join. People already here can rejoin."
      >
        <Switch
          id="setting-lock"
          checked={settings.locked}
          disabled={!isOwner}
          onCheckedChange={(locked) => void run(() => roomActions.setLocked(client, locked))}
          data-testid="setting-lock"
        />
      </Row>
      <Row
        id="setting-host-only"
        label="Only the owner controls playback"
        hint="Also limits who can switch modes."
      >
        <Switch
          id="setting-host-only"
          checked={settings.hostOnlyControls}
          disabled={!isOwner}
          onCheckedChange={(v) => void update({ hostOnlyControls: v })}
        />
      </Row>
      <Row
        id="setting-buffering"
        label="Wait for buffering"
        hint="Netflix: pause everyone while someone buffers."
      >
        <Switch
          id="setting-buffering"
          checked={settings.syncBuffering}
          disabled={!isOwner}
          onCheckedChange={(v) => void update({ syncBuffering: v })}
        />
      </Row>
      <Row
        id="setting-autosync"
        label="Automatic drift correction"
        hint="Netflix: keep everyone within a fraction of a second."
      >
        <Switch
          id="setting-autosync"
          checked={settings.autoSync}
          disabled={!isOwner}
          onCheckedChange={(v) => void update({ autoSync: v })}
        />
      </Row>
    </section>
  );
}

function StreamingSection() {
  const quality = usePreferencesStore((s) => s.quality);
  const viewers = useParticipantStore((s) => Math.max(1, s.participants.length - 1));
  return (
    <section className="flex flex-col gap-3" aria-labelledby="streaming-heading">
      <div className="flex flex-col gap-0.5">
        <h3 id="streaming-heading" className="text-sm font-semibold">
          Screen sharing defaults
        </h3>
        <p className="text-xs text-muted-foreground">
          Used when you share. Changes apply immediately while you’re sharing.
        </p>
      </div>
      <QualityPicker
        value={quality}
        viewers={viewers}
        onChange={(q) =>
          void updateQuality(q).catch((error: unknown) => toast.error(errorMessage(error)))
        }
      />
    </section>
  );
}

function PreferencesSection() {
  const showDiagnostics = usePreferencesStore((s) => s.showDiagnostics);
  const update = usePreferencesStore((s) => s.update);
  const { theme, setTheme } = useTheme();
  return (
    <section className="flex flex-col gap-4" aria-labelledby="prefs-heading">
      <h3 id="prefs-heading" className="text-sm font-semibold">
        Preferences
      </h3>
      <Row id="pref-theme" label="Theme">
        <Select value={theme ?? "dark"} onValueChange={setTheme}>
          <SelectTrigger id="pref-theme" className="w-28" data-testid="pref-theme">
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="dark">Dark</SelectItem>
            <SelectItem value="light">Light</SelectItem>
            <SelectItem value="system">System</SelectItem>
          </SelectContent>
        </Select>
      </Row>
      <Row
        id="pref-diagnostics"
        label="Show diagnostics"
        hint="Connection and sync details in the side panel."
      >
        <Switch
          id="pref-diagnostics"
          checked={showDiagnostics}
          onCheckedChange={(v) => update({ showDiagnostics: v })}
          data-testid="pref-diagnostics"
        />
      </Row>
    </section>
  );
}
