import { Button } from "@together/ui/components/button";
import { ArrowLeftIcon, CheckIcon, ClapperboardIcon, PanelTopIcon } from "lucide-react";
import type { Metadata } from "next";
import Link from "next/link";
import { ExtensionStatus } from "@/components/landing/extension-status";
import { Logo } from "@/components/logo";
import { ThemeToggle } from "@/components/theme-toggle";

export const metadata: Metadata = { title: "The browser extension" };

const DOES = [
  "Keeps play, pause and skipping in step on Netflix for everyone in the room",
  "Lets you share a browser tab in one click from the toolbar",
  "Never sees your Netflix password, your account or the video itself",
];

export default function ExtensionPage() {
  return (
    <div className="min-h-dvh bg-glow">
      <div className="mx-auto flex min-h-dvh w-full max-w-2xl flex-col px-5">
        <header className="flex h-16 items-center justify-between">
          <Logo />
          <ThemeToggle />
        </header>
        <main className="flex flex-1 flex-col gap-8 py-10">
          <div className="flex flex-col gap-3">
            <h1 className="font-display text-4xl font-semibold tracking-tight">
              The Together extension
            </h1>
            <p className="text-lg text-muted-foreground">
              A small helper for Chrome. You only need it for Netflix Party. Watching a screen
              someone shares works in any browser without it.
            </p>
          </div>

          <ExtensionStatus />

          <section className="grid gap-3 sm:grid-cols-2" aria-label="Who needs it">
            <div className="flex flex-col gap-2 rounded-2xl border bg-card p-5">
              <ClapperboardIcon className="size-5 text-primary" aria-hidden="true" />
              <h2 className="font-medium">Netflix Party</h2>
              <p className="text-sm text-muted-foreground">
                Everyone in the room needs the extension and their own Netflix account.
              </p>
            </div>
            <div className="flex flex-col gap-2 rounded-2xl border bg-card p-5">
              <PanelTopIcon className="size-5 text-primary" aria-hidden="true" />
              <h2 className="font-medium">Screen sharing</h2>
              <p className="text-sm text-muted-foreground">
                Not needed. Share from the room page, and friends watch with just the link.
              </p>
            </div>
          </section>

          <section className="flex flex-col gap-3" aria-labelledby="does-heading">
            <h2 id="does-heading" className="font-display text-2xl font-semibold">
              What it does
            </h2>
            <ul className="flex flex-col gap-2">
              {DOES.map((item) => (
                <li key={item} className="flex gap-2.5 text-muted-foreground">
                  <CheckIcon className="mt-1 size-4 shrink-0 text-success" aria-hidden="true" />
                  {item}
                </li>
              ))}
            </ul>
          </section>

          <section className="flex flex-col gap-3" aria-labelledby="get-heading">
            <h2 id="get-heading" className="font-display text-2xl font-semibold">
              How to get it
            </h2>
            <p className="text-muted-foreground">
              The extension isn’t in the Chrome Web Store yet. Ask whoever runs this Together site
              for a copy, then reload this page once it’s installed.
            </p>
            <details className="group rounded-2xl border bg-card p-5">
              <summary className="cursor-pointer font-medium">
                Installing from the source code (for developers)
              </summary>
              <ol className="mt-4 flex list-decimal flex-col gap-2 pl-5 text-sm text-muted-foreground">
                <li>
                  Build it:{" "}
                  <code className="rounded bg-muted px-1.5 py-0.5 text-xs text-foreground">
                    pnpm --filter @together/extension build
                  </code>
                </li>
                <li>
                  Open{" "}
                  <code className="rounded bg-muted px-1.5 py-0.5 text-xs text-foreground">
                    chrome://extensions
                  </code>{" "}
                  and turn on <span className="font-medium text-foreground">Developer mode</span>.
                </li>
                <li>
                  Choose <span className="font-medium text-foreground">Load unpacked</span> and pick{" "}
                  <code className="rounded bg-muted px-1.5 py-0.5 text-xs text-foreground">
                    apps/extension/.output/chrome-mv3
                  </code>
                  .
                </li>
              </ol>
            </details>
          </section>

          <Button variant="outline" className="w-fit" asChild>
            <Link href="/">
              <ArrowLeftIcon /> Back to Together
            </Link>
          </Button>
        </main>
      </div>
    </div>
  );
}
