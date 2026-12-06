import { ClapperboardIcon, MonitorUpIcon } from "lucide-react";
import { ExtensionNotice } from "@/components/landing/extension-notice";
import { StartPanel } from "@/components/landing/start-panel";
import { Logo } from "@/components/logo";
import { ThemeToggle } from "@/components/theme-toggle";

export default function HomePage() {
  return (
    <div className="mx-auto flex min-h-dvh w-full max-w-3xl flex-col px-5">
      <header className="flex h-16 items-center justify-between">
        <Logo />
        <ThemeToggle />
      </header>
      <main className="flex flex-1 flex-col gap-10 py-10 sm:py-16">
        <section className="flex flex-col gap-3">
          <h1 className="text-3xl font-semibold tracking-tight sm:text-4xl">
            Watch together, wherever you are.
          </h1>
          <p className="max-w-xl text-muted-foreground">
            Private rooms for two or more people. Keep Netflix in sync, or share a tab, window or
            screen with sound — no accounts, no tracking.
          </p>
        </section>
        <StartPanel />
        <section className="grid gap-6 sm:grid-cols-2">
          <div className="flex gap-3">
            <ClapperboardIcon className="mt-0.5 size-5 shrink-0 text-primary" />
            <div className="flex flex-col gap-1">
              <h2 className="font-medium">Netflix Party</h2>
              <p className="text-sm text-muted-foreground">
                Everyone streams from their own Netflix account. Play, pause, seeking and episode
                changes stay in sync, with automatic drift correction.
              </p>
            </div>
          </div>
          <div className="flex gap-3">
            <MonitorUpIcon className="mt-0.5 size-5 shrink-0 text-primary" />
            <div className="flex flex-col gap-1">
              <h2 className="font-medium">Screen sharing</h2>
              <p className="text-sm text-muted-foreground">
                Peer-to-peer WebRTC up to 4K60 with shared audio. Viewers just open the link — on
                desktop or mobile.
              </p>
            </div>
          </div>
        </section>
        <ExtensionNotice />
      </main>
      <footer className="py-6 text-xs text-muted-foreground">
        Self-hosted. Media never passes through the Together server.
      </footer>
    </div>
  );
}
