import {
  ClapperboardIcon,
  EyeOffIcon,
  type LucideIcon,
  PanelTopIcon,
  PopcornIcon,
  SendIcon,
  ShieldCheckIcon,
  SparklesIcon,
  UserRoundCheckIcon,
} from "lucide-react";
import type { ReactNode } from "react";
import { ExtensionNotice } from "@/components/landing/extension-notice";
import { RoomPreview } from "@/components/landing/room-preview";
import { StartPanel } from "@/components/landing/start-panel";
import { Logo, LogoMark } from "@/components/logo";
import { ThemeToggle } from "@/components/theme-toggle";

const STEPS: Array<{ icon: LucideIcon; title: string; text: string }> = [
  {
    icon: SparklesIcon,
    title: "Make a room",
    text: "Type your name and you’re in. It takes a second.",
  },
  {
    icon: SendIcon,
    title: "Send the link",
    text: "Text it, email it, drop it in the group chat. Friends just open it.",
  },
  {
    icon: PopcornIcon,
    title: "Press play together",
    text: "Share a tab or sync Netflix, and talk and laugh while you watch.",
  },
];

const PROMISES: Array<{ icon: LucideIcon; title: string; text: string }> = [
  {
    icon: UserRoundCheckIcon,
    title: "No accounts",
    text: "Nobody signs up for anything. A name is all you need.",
  },
  {
    icon: EyeOffIcon,
    title: "Nothing recorded",
    text: "What you watch and say isn’t recorded or stored anywhere.",
  },
  {
    icon: ShieldCheckIcon,
    title: "Just your friends",
    text: "Rooms are private: only people with your link can come in, and you can lock the door.",
  },
];

export default function HomePage() {
  return (
    <div className="min-h-dvh overflow-x-clip bg-glow">
      <div className="mx-auto flex min-h-dvh w-full max-w-6xl flex-col px-5 sm:px-8">
        <header className="flex h-16 items-center justify-between">
          <Logo />
          <ThemeToggle />
        </header>

        <main className="flex flex-1 flex-col gap-20 pt-8 pb-16 sm:gap-28 sm:pt-14">
          <section className="grid items-center gap-14 lg:grid-cols-[1fr_1.05fr] lg:gap-12">
            <div className="flex flex-col gap-6 duration-500 animate-in fade-in slide-in-from-bottom-2">
              <span className="inline-flex w-fit items-center gap-2 rounded-full border bg-card/60 px-3 py-1 text-xs font-medium text-muted-foreground backdrop-blur">
                <PopcornIcon className="size-3.5 text-primary" aria-hidden="true" />
                Movie night, wherever you are
              </span>
              <h1 className="font-display text-4xl leading-[1.05] font-semibold tracking-tight text-balance sm:text-6xl">
                Watch together, <span className="text-primary">like you’re on the same couch.</span>
              </h1>
              <p className="max-w-xl text-lg text-pretty text-muted-foreground">
                Make a private room, send the link, and watch with your friends. Talk and see each
                other while you watch. They just open the link.
              </p>
              <StartPanel />
            </div>
            <RoomPreview className="mx-auto w-full max-w-xl duration-700 animate-in fade-in slide-in-from-bottom-4 lg:max-w-none" />
          </section>

          <section aria-labelledby="how-heading" className="flex flex-col gap-8">
            <SectionHeading id="how-heading" eyebrow="How it works">
              Three steps to the sofa
            </SectionHeading>
            <ol className="grid gap-4 sm:grid-cols-3">
              {STEPS.map(({ icon: Icon, title, text }, index) => (
                <li key={title} className="flex flex-col gap-3 rounded-2xl border bg-card/60 p-5">
                  <span className="flex items-center gap-3">
                    <span className="flex size-9 items-center justify-center rounded-full bg-primary/15 text-primary">
                      <Icon className="size-4.5" aria-hidden="true" />
                    </span>
                    <span className="text-xs font-semibold text-muted-foreground">
                      Step {index + 1}
                    </span>
                  </span>
                  <h3 className="font-display text-xl font-semibold">{title}</h3>
                  <p className="text-sm text-muted-foreground">{text}</p>
                </li>
              ))}
            </ol>
          </section>

          <section aria-labelledby="ways-heading" className="flex flex-col gap-8">
            <SectionHeading id="ways-heading" eyebrow="Two ways to watch">
              Bring whatever you’re into
            </SectionHeading>
            <div className="grid gap-4 md:grid-cols-2">
              <WayCard
                icon={PanelTopIcon}
                title="Share a tab or your screen"
                text="Show anything that plays in your browser (a film, a show, a video) with its sound. Friends watch from a computer or a phone, with nothing to install."
              />
              <WayCard
                icon={ClapperboardIcon}
                title="Netflix Party"
                text="Everyone streams from their own Netflix account, and Together keeps play, pause and skipping in step for the whole room."
              >
                <ExtensionNotice />
              </WayCard>
            </div>
          </section>

          <section
            aria-labelledby="promise-heading"
            className="flex flex-col gap-8 rounded-3xl border bg-card/60 p-6 sm:p-10"
          >
            <SectionHeading id="promise-heading" eyebrow="Private by design">
              Your movie night stays yours
            </SectionHeading>
            <ul className="grid gap-6 sm:grid-cols-3">
              {PROMISES.map(({ icon: Icon, title, text }) => (
                <li key={title} className="flex gap-3">
                  <Icon className="mt-0.5 size-5 shrink-0 text-primary" aria-hidden="true" />
                  <div className="flex flex-col gap-1">
                    <h3 className="font-medium">{title}</h3>
                    <p className="text-sm text-muted-foreground">{text}</p>
                  </div>
                </li>
              ))}
            </ul>
          </section>
        </main>

        <footer className="flex flex-col gap-2 border-t py-6 text-sm text-muted-foreground sm:flex-row sm:items-center sm:justify-between">
          <span className="flex items-center gap-2 font-medium text-foreground">
            <LogoMark className="size-5" /> Together
          </span>
          <span>Private by design: no accounts, nothing recorded.</span>
        </footer>
      </div>
    </div>
  );
}

function SectionHeading({
  id,
  eyebrow,
  children,
}: {
  id: string;
  eyebrow: string;
  children: ReactNode;
}) {
  return (
    <div className="flex flex-col gap-2">
      <span className="text-xs font-semibold tracking-wider text-primary uppercase">{eyebrow}</span>
      <h2 id={id} className="font-display text-3xl font-semibold tracking-tight sm:text-4xl">
        {children}
      </h2>
    </div>
  );
}

function WayCard({
  icon: Icon,
  title,
  text,
  children,
}: {
  icon: LucideIcon;
  title: string;
  text: string;
  children?: ReactNode;
}) {
  return (
    <div className="flex flex-col gap-3 rounded-2xl border bg-card p-6">
      <span className="flex size-11 items-center justify-center rounded-xl bg-primary/15 text-primary">
        <Icon className="size-5" aria-hidden="true" />
      </span>
      <h3 className="font-display text-2xl font-semibold">{title}</h3>
      <p className="text-muted-foreground">{text}</p>
      {children}
    </div>
  );
}
