"use client";

import type { RoomSettingsPatch } from "@together/shared";
import { Button } from "@together/ui/components/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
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
import { Switch } from "@together/ui/components/switch";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@together/ui/components/tabs";
import { useTheme } from "next-themes";
import { useState, type FormEvent, type ReactNode } from "react";
import { toast } from "sonner";
import { useIsOwner, useMe, useRoomClient } from "@/hooks/use-room";
import { errorMessage } from "@/lib/errors";
import { roomActions } from "@/services/room-service";
import { updateQuality } from "@/services/screen-share-service";
import { usePreferencesStore } from "@/stores/preferences-store";
import { useParticipantStore, useRoomStore } from "@/stores/room-store";
import { useRoomUiStore, type SettingsTab } from "@/stores/room-ui-store";
import { QualityChoice } from "./quality-choice";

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

/** Opened from the header's menu; the tab can be chosen by whoever opens it. */
export function SettingsDialog() {
  const open = useRoomUiStore((s) => s.dialog === "settings");
  const tab = useRoomUiStore((s) => s.settingsTab);
  const close = useRoomUiStore((s) => s.close);
  const setTab = useRoomUiStore((s) => s.setSettingsTab);
  const isOwner = useIsOwner();
  // The Room tab is the owner's; anyone else landing on it sees their own settings instead.
  const activeTab: SettingsTab = tab === "room" && !isOwner ? "you" : tab;

  return (
    <Dialog open={open} onOpenChange={(next) => !next && close()}>
      <DialogContent
        className="max-h-[90dvh] max-w-xl overflow-y-auto"
        data-testid="settings-dialog"
      >
        <DialogHeader>
          <DialogTitle>Settings</DialogTitle>
          <DialogDescription>Make the room work the way you like.</DialogDescription>
        </DialogHeader>
        <Tabs value={activeTab} onValueChange={(v) => setTab(v as SettingsTab)} className="gap-5">
          <TabsList className="w-full">
            <TabsTrigger value="you" data-testid="settings-tab-you">
              You
            </TabsTrigger>
            {isOwner && (
              <TabsTrigger value="room" data-testid="settings-tab-room">
                Room
              </TabsTrigger>
            )}
            <TabsTrigger value="advanced" data-testid="settings-tab-advanced">
              Advanced
            </TabsTrigger>
          </TabsList>
          <TabsContent value="you" className="flex flex-col gap-5">
            <NameForm />
            <ThemeRow />
          </TabsContent>
          {isOwner && (
            <TabsContent value="room">
              <RoomSettingsSection />
            </TabsContent>
          )}
          <TabsContent value="advanced" className="flex flex-col gap-6">
            <StreamingSection />
            <DiagnosticsRow />
          </TabsContent>
        </Tabs>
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
      <p className="text-xs text-muted-foreground">This is how everyone in the room sees you.</p>
    </form>
  );
}

function ThemeRow() {
  const { theme, setTheme } = useTheme();
  return (
    <Row id="pref-theme" label="Theme">
      <Select value={theme ?? "dark"} onValueChange={setTheme}>
        <SelectTrigger id="pref-theme" className="w-32" data-testid="pref-theme">
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="dark">Dark</SelectItem>
          <SelectItem value="light">Light</SelectItem>
          <SelectItem value="system">Match my device</SelectItem>
        </SelectContent>
      </Select>
    </Row>
  );
}

function RoomSettingsSection() {
  const client = useRoomClient();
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
    <section className="flex flex-col gap-5" aria-label="Room settings">
      <Row
        id="setting-lock"
        label="Lock the room"
        hint="Nobody new can join. Anyone already here can still come back."
      >
        <Switch
          id="setting-lock"
          checked={settings.locked}
          onCheckedChange={(locked) => void run(() => roomActions.setLocked(client, locked))}
          data-testid="setting-lock"
        />
      </Row>
      <Row
        id="setting-max"
        label="Room size"
        hint="The most people who can be in the room at once."
      >
        <Select
          value={String(settings.maxParticipants)}
          onValueChange={(v) => void update({ maxParticipants: Number(v) })}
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
        id="setting-host-only"
        label="Only I control what’s playing"
        hint="Others can still watch and talk, but only you can play, pause or switch."
      >
        <Switch
          id="setting-host-only"
          checked={settings.hostOnlyControls}
          onCheckedChange={(v) => void update({ hostOnlyControls: v })}
        />
      </Row>
      <div className="flex flex-col gap-4 rounded-xl border bg-muted/40 p-4">
        <p className="text-xs font-semibold tracking-wide text-muted-foreground uppercase">
          Netflix Party
        </p>
        <Row
          id="setting-buffering"
          label="Wait for everyone"
          hint="Pause the room while someone’s video is still loading."
        >
          <Switch
            id="setting-buffering"
            checked={settings.syncBuffering}
            onCheckedChange={(v) => void update({ syncBuffering: v })}
          />
        </Row>
        <Row
          id="setting-autosync"
          label="Keep everyone in step"
          hint="Quietly nudge anyone who drifts ahead or behind."
        >
          <Switch
            id="setting-autosync"
            checked={settings.autoSync}
            onCheckedChange={(v) => void update({ autoSync: v })}
          />
        </Row>
      </div>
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
          Screen sharing quality
        </h3>
        <p className="text-xs text-muted-foreground">
          Used whenever you share. Changes apply straight away if you’re sharing now.
        </p>
      </div>
      <QualityChoice
        value={quality}
        viewers={viewers}
        onChange={(q) =>
          void updateQuality(q).catch((error: unknown) => toast.error(errorMessage(error)))
        }
      />
    </section>
  );
}

function DiagnosticsRow() {
  const showDiagnostics = usePreferencesStore((s) => s.showDiagnostics);
  const update = usePreferencesStore((s) => s.update);
  return (
    <Row
      id="pref-diagnostics"
      label="Show connection details"
      hint="Technical numbers in the people panel, handy when something isn’t working."
    >
      <Switch
        id="pref-diagnostics"
        checked={showDiagnostics}
        onCheckedChange={(v) => update({ showDiagnostics: v })}
        data-testid="pref-diagnostics"
      />
    </Row>
  );
}
