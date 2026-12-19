async function openDevice() {
  const adapter = await navigator.gpu?.requestAdapter();
  if (!adapter || adapter.info?.isFallbackAdapter) return null;
  // WebSR runs its networks in half precision when the device allows it, as its own setup does.
  const requiredFeatures: GPUFeatureName[] = adapter.features.has("shader-f16")
    ? ["shader-f16"]
    : [];
  return adapter.requestDevice({ requiredFeatures });
}

function createSession() {
  const lost = new AbortController();
  const session = {
    device: openDevice().catch(() => null),
    users: 0,
    timer: 0,
    lost: lost.signal,
  };

  void session.device.then(async (device) => {
    if (device) await device.lost;
    if (shared === session) shared = undefined;
    lost.abort();
  });
  return session;
}

let shared: ReturnType<typeof createSession> | undefined;

/** Share a GPU device across tiles. Give replacement tiles a chance to reuse it
 * when a layout change unmounts the last user before mounting the new one. */
export async function acquireDevice(signal: AbortSignal, onLost: () => void) {
  if (signal.aborted) return null;
  const session = (shared ??= createSession());
  clearTimeout(session.timer);
  session.users++;
  signal.addEventListener(
    "abort",
    () => {
      if (--session.users > 0) return;
      session.timer = window.setTimeout(() => {
        if (shared !== session) return;
        shared = undefined;
        void session.device.then((device) => device?.destroy());
      }, 200);
    },
    { once: true },
  );

  const device = await session.device;
  if (!device || signal.aborted || session.lost.aborted) return null;
  session.lost.addEventListener("abort", onLost, { signal });
  return device;
}
