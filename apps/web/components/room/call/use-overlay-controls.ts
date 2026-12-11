"use client";

import { useEffect, useState } from "react";
import { useElementSize } from "@/hooks/use-element-size";

/** How far above the controls (CSS pixels) the mouse brings them up. */
const REACH = 80;
/** How long a tap shows them for on a touch screen. */
const TAP_SHOW_MS = 3_000;
/** Keeps them up: keyboard focus in them, or a menu opened from them. */
const HOLDING = ':focus-visible, [aria-haspopup][aria-expanded="true"]';
/** A tap on one of these is for it. A tap anywhere else (the picture) shows or hides them. */
const INTERACTIVE =
  'a[href], button, input, select, textarea, [role="button"], [role="dialog"], [role="listbox"], [role="menu"], [role="separator"], [role="slider"], [role="toolbar"]';

/**
 * In full screen the call's controls float over the bottom of the stage, out of sight until
 * wanted. With a mouse they come up while it is at the bottom of the screen. On a touch screen a
 * tap on the picture shows or hides them, and they go away a few seconds after the last tap (they
 * also show for a moment on entering full screen, so they can be found). Keyboard focus in them,
 * or a menu opened from them, keeps them up.
 *
 * Put `ref` on the element holding the controls. `inset` is how much of the stage's bottom they
 * cover while shown, so the content's own controls can move above them.
 */
export function useOverlayControls(stage: HTMLElement | null, fullscreen: boolean) {
  const { ref, element: controls, height } = useElementSize<HTMLDivElement>();
  const [near, setNear] = useState(false);
  const [tapped, setTapped] = useState(false);
  const [held, setHeld] = useState(false);

  useEffect(() => {
    if (!stage || !controls) return;
    const active = () => document.fullscreenElement === stage;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let showingForTap = false;
    let lastPointer = "";

    const showForTap = (show: boolean) => {
      showingForTap = show;
      setTapped(show);
      clearTimeout(timer);
      if (show) timer = setTimeout(() => showForTap(false), TAP_SHOW_MS);
    };
    const onFullscreenChange = () => {
      setNear(false);
      showForTap(active() && window.matchMedia("(hover: none)").matches);
    };
    const onPointerMove = (event: PointerEvent) => {
      if (!active() || event.pointerType === "touch") return;
      setNear(event.clientY >= controls.getBoundingClientRect().top - REACH);
    };
    const onPointerLeave = (event: PointerEvent) => {
      if (event.pointerType !== "touch") setNear(false);
    };
    const onPointerDown = (event: PointerEvent) => {
      lastPointer = event.pointerType;
    };
    // On the click, not the press: by then the tap has landed, so controls that come up under
    // the finger can't take it.
    const onClick = (event: MouseEvent) => {
      const pointer = event instanceof PointerEvent ? event.pointerType : lastPointer;
      if (!active() || pointer !== "touch") return;
      const target = event.target instanceof Element ? event.target : null;
      const onPicture = !target?.closest(INTERACTIVE);
      showForTap(onPicture ? !showingForTap : true);
    };
    const onHoldChange = () => setHeld(controls.querySelector(HOLDING) !== null);
    const menus = new MutationObserver(onHoldChange);
    menus.observe(controls, { subtree: true, attributeFilter: ["aria-expanded"] });

    document.addEventListener("fullscreenchange", onFullscreenChange);
    stage.addEventListener("pointermove", onPointerMove);
    stage.addEventListener("pointerleave", onPointerLeave);
    stage.addEventListener("pointerdown", onPointerDown, true);
    stage.addEventListener("click", onClick, true);
    controls.addEventListener("focusin", onHoldChange);
    controls.addEventListener("focusout", onHoldChange);
    return () => {
      clearTimeout(timer);
      menus.disconnect();
      document.removeEventListener("fullscreenchange", onFullscreenChange);
      stage.removeEventListener("pointermove", onPointerMove);
      stage.removeEventListener("pointerleave", onPointerLeave);
      stage.removeEventListener("pointerdown", onPointerDown, true);
      stage.removeEventListener("click", onClick, true);
      controls.removeEventListener("focusin", onHoldChange);
      controls.removeEventListener("focusout", onHoldChange);
    };
  }, [stage, controls]);

  const shown = fullscreen && (near || tapped || held);
  return { ref, shown, inset: shown ? height : 0 };
}
