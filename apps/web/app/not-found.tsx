import { Button } from "@vibe/ui/components/button";
import Link from "next/link";
import { LivingRoom } from "@/components/living-room";

export default function NotFound() {
  return (
    <main className="relative flex min-h-dvh flex-col items-center justify-end gap-5 overflow-hidden p-6 pb-[14dvh] text-center">
      <LivingRoom dim preload className="absolute inset-x-0 top-0 h-[70dvh]" />
      <div className="relative flex flex-col gap-2">
        <h1 className="font-display text-4xl font-bold sm:text-5xl">This page wandered off</h1>
        <p className="max-w-sm text-lg text-muted-foreground">
          The link might be cut short. Check it, or start a new room.
        </p>
      </div>
      <Button size="lg" className="relative" asChild>
        <Link href="/">Go to Vibe</Link>
      </Button>
    </main>
  );
}
