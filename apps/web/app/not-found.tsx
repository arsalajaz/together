import { Button } from "@together/ui/components/button";
import Link from "next/link";
import { CouchScene } from "@/components/illustrations";

export default function NotFound() {
  return (
    <main className="flex min-h-dvh flex-col items-center justify-center gap-5 bg-glow p-6 text-center">
      <CouchScene variant="empty" className="max-w-64" />
      <div className="flex flex-col gap-2">
        <h1 className="font-display text-3xl font-semibold">This page wandered off</h1>
        <p className="max-w-sm text-muted-foreground">
          The link might be cut short. Check it, or start a new room.
        </p>
      </div>
      <Button size="lg" asChild>
        <Link href="/">Go to Together</Link>
      </Button>
    </main>
  );
}
