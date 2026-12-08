import {
  EyeOffIcon,
  type LucideIcon,
  MonitorIcon,
  PopcornIcon,
  SendIcon,
  ShieldCheckIcon,
  SparklesIcon,
  UserRoundCheckIcon,
} from "lucide-react";
import type { ReactNode } from "react";
import { ExtensionNotice } from "@/components/landing/extension-notice";
import { StartPanel } from "@/components/landing/start-panel";
import { LivingRoom } from "@/components/living-room";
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
    text: "Share your screen or open Netflix, and talk while you watch.",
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
    text: "Only people with your link can come in, and you can lock the door.",
  },
];

export default function HomePage() {
  return (
    <div className="relative min-h-dvh overflow-x-clip">
      <LivingRoom preload className="absolute inset-x-0 top-0 h-[44dvh] sm:h-[88dvh]" />

      <div className="relative mx-auto flex min-h-dvh w-full max-w-6xl flex-col px-4 sm:px-6">
        <header className="sticky top-3 z-30 pt-3">
          <div className="glass flex h-14 items-center justify-between rounded-2xl pr-2 pl-4">
            <Logo />
            <ThemeToggle />
          </div>
        </header>

        <main className="flex flex-1 flex-col gap-24 pb-20 sm:gap-32">
          <section className="flex min-h-[calc(100dvh-5.5rem)] flex-col items-center justify-end gap-7 pt-[26dvh] pb-10 text-center sm:pt-0 sm:pb-14">
            <div className="flex flex-col items-center gap-4 duration-700 ease-out animate-in fade-in slide-in-from-bottom-3">
              <h1 className="font-display text-[2.6rem] leading-[1.04] font-bold text-balance sm:text-7xl">
                Watch together,
                <br className="max-sm:hidden" /> wherever you are.
              </h1>
              <p className="max-w-xl text-lg text-pretty text-muted-foreground sm:text-xl">
                A private room for you and your friends. Share a screen or watch Netflix in sync,
                and talk while you watch, like you’re on the same couch.
              </p>
            </div>
            <StartPanel />
          </section>

          <section aria-labelledby="how-heading" className="flex flex-col gap-8">
            <SectionHeading id="how-heading" eyebrow="How it works">
              Three steps to the sofa.
            </SectionHeading>
            <ol className="grid gap-4 sm:grid-cols-3">
              {STEPS.map(({ icon: Icon, title, text }, index) => (
                <li key={title} className="glass flex flex-col gap-3 rounded-2xl p-6">
                  <span className="flex items-center justify-between">
                    <span className="flex size-10 items-center justify-center rounded-xl bg-primary/12 text-primary">
                      <Icon className="size-5" aria-hidden="true" />
                    </span>
                    <span className="text-sm font-medium text-muted-foreground tabular-nums">
                      {index + 1}
                    </span>
                  </span>
                  <h3 className="text-lg font-semibold">{title}</h3>
                  <p className="text-sm text-muted-foreground">{text}</p>
                </li>
              ))}
            </ol>
          </section>

          <section aria-labelledby="ways-heading" className="flex flex-col gap-8">
            <SectionHeading id="ways-heading" eyebrow="Two ways to watch">
              Bring whatever you’re into.
            </SectionHeading>
            <div className="grid gap-4 md:grid-cols-2">
              <WayCard
                icon={<MonitorIcon className="size-6" aria-hidden="true" />}
                tone="bg-primary/12 text-primary"
                title="Share your screen"
                text="Show anything that plays on your computer, with its sound. Friends watch from a computer or a phone, with nothing to install."
              />
              <WayCard
                icon={
                  <span
                    className="font-display text-3xl leading-none font-black tracking-tighter"
                    aria-hidden="true"
                  >
                    N
                  </span>
                }
                tone="bg-[#e50914]/10 text-[#e50914] dark:bg-[#e50914]/20 dark:text-[#ff4d55]"
                title="Watch Netflix"
                text="Everyone streams from their own Netflix account, and Vibe keeps play, pause and skipping in step for the whole room."
              >
                <ExtensionNotice />
              </WayCard>
            </div>
          </section>

          <section
            aria-labelledby="promise-heading"
            className="glass flex flex-col gap-8 rounded-3xl p-6 sm:p-10"
          >
            <SectionHeading id="promise-heading" eyebrow="Private by design">
              Your movie night stays yours.
            </SectionHeading>
            <ul className="grid gap-6 sm:grid-cols-3">
              {PROMISES.map(({ icon: Icon, title, text }) => (
                <li key={title} className="flex gap-3">
                  <Icon className="mt-0.5 size-5 shrink-0 text-primary" aria-hidden="true" />
                  <div className="flex flex-col gap-1">
                    <h3 className="font-semibold">{title}</h3>
                    <p className="text-sm text-muted-foreground">{text}</p>
                  </div>
                </li>
              ))}
            </ul>
          </section>
        </main>

        <footer className="flex flex-col gap-2 border-t border-foreground/[0.06] py-6 text-sm text-muted-foreground sm:flex-row sm:items-center sm:justify-between">
          <span className="flex items-center gap-2 font-semibold text-foreground">
            <LogoMark className="size-5" /> Vibe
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
      <span className="text-sm font-semibold text-primary">{eyebrow}</span>
      <h2 id={id} className="font-display text-3xl font-bold sm:text-5xl">
        {children}
      </h2>
    </div>
  );
}

function WayCard({
  icon,
  tone,
  title,
  text,
  children,
}: {
  icon: ReactNode;
  tone: string;
  title: string;
  text: string;
  children?: ReactNode;
}) {
  return (
    <div className="glass flex flex-col gap-3 rounded-3xl p-6 sm:p-7">
      <span className={`flex size-14 items-center justify-center rounded-2xl ${tone}`}>{icon}</span>
      <h3 className="text-2xl font-semibold">{title}</h3>
      <p className="text-muted-foreground">{text}</p>
      {children}
    </div>
  );
}
