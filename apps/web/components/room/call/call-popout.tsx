"use client";

import { createPortal } from "react-dom";
import { resolveCallLayout } from "@/lib/call-layout";
import { useCallStore } from "@/stores/call-store";
import { CallControls } from "./call-controls";
import { InPopoutContext } from "./hint";
import { PhotoNotice } from "./photos";
import { StageBody } from "./stage-body";
import { useLayoutInput } from "./use-stage";

/**
 * The call's picture-in-picture window (services/call-popout-service.ts): the people only,
 * in the same layout as the page, with the essential controls.
 */
export function CallPopout() {
  const popout = useCallStore((s) => s.popout);
  if (!popout) return null;
  return createPortal(
    <InPopoutContext value={true}>
      <PopoutView />
    </InPopoutContext>,
    popout.document.body,
  );
}

function PopoutView() {
  // The shared screen and the watch party stay in their own tabs.
  const input = useLayoutInput(false);
  if (!input) return null;
  return (
    <div
      className="relative flex h-dvh flex-col gap-1.5 bg-background p-1.5 text-foreground"
      data-testid="call-popout-view"
    >
      <div className="pointer-events-none absolute inset-x-0 top-3 z-20 px-3">
        <PhotoNotice />
      </div>
      <StageBody
        input={input}
        layout={resolveCallLayout(input)}
        placement="bottom"
        variant="popout"
      />
      <CallControls variant="popout" />
    </div>
  );
}
