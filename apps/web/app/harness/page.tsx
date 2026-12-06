import type { Metadata } from "next";
import { notFound } from "next/navigation";
import { connection } from "next/server";
import { SyncHarness } from "@/components/harness/sync-harness";
import { readRuntimeConfig } from "@/lib/config";

export const metadata: Metadata = {
  title: "Sync harness",
  robots: { index: false, follow: false },
};

/**
 * Development/test page: drives the real SyncController, socket client and server with a local
 * HTML5 media element. Disabled in production unless ENABLE_TEST_HARNESS=true.
 */
export default async function HarnessPage() {
  await connection();
  if (!readRuntimeConfig().harnessEnabled) notFound();
  return <SyncHarness />;
}
