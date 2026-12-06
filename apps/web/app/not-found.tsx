import { Button } from "@together/ui/components/button";
import Link from "next/link";

export default function NotFound() {
  return (
    <main className="flex min-h-dvh flex-col items-center justify-center gap-4 p-6 text-center">
      <h1 className="text-xl font-semibold">Page not found</h1>
      <p className="text-sm text-muted-foreground">
        Check the invitation link, or start a new room.
      </p>
      <Button asChild>
        <Link href="/">Go to Together</Link>
      </Button>
    </main>
  );
}
