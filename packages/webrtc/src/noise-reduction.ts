import type { RnnoiseWorkletNode } from "@sapphi-red/web-noise-suppressor";

/**
 * Where the app serves RNNoise's AudioWorklet and WebAssembly builds. They come from
 * @sapphi-red/web-noise-suppressor; the web app copies them into its public files.
 */
export interface NoiseReducerAssets {
  workletUrl: string;
  wasmUrl: string;
  /** Faster build for browsers with WebAssembly SIMD (all current ones). */
  simdWasmUrl: string;
}

/** RNNoise only works on 48 kHz audio. */
const SAMPLE_RATE = 48_000;
/** How long to wait for the browser to start audio processing before giving up. */
const START_TIMEOUT_MS = 2_000;

export function isNoiseReductionSupported(): boolean {
  return (
    typeof AudioContext !== "undefined" &&
    typeof AudioWorkletNode !== "undefined" &&
    typeof WebAssembly !== "undefined"
  );
}

/**
 * Imported on first use: the library subclasses AudioWorkletNode as it loads, which throws
 * wherever Web Audio is missing (server rendering, tests).
 */
const loadLibrary = () => import("@sapphi-red/web-noise-suppressor");

let binary: Promise<ArrayBuffer> | null = null;

/** Fetches the WebAssembly binary once per page (again after a failure). */
function loadBinary(assets: NoiseReducerAssets): Promise<ArrayBuffer> {
  if (!binary) {
    const loading = (async () => {
      const { loadRnnoise } = await loadLibrary();
      const wasm = await loadRnnoise({ url: assets.wasmUrl, simdUrl: assets.simdWasmUrl });
      // The worklet compiles the binary itself and, if that fails, outputs silence without
      // reporting anything. Compiling it here first turns a missing file or a CSP without
      // 'wasm-unsafe-eval' into an error, so the call keeps the plain microphone instead.
      await WebAssembly.compile(wasm);
      return wasm;
    })();
    binary = loading;
    loading.catch(() => {
      if (binary === loading) binary = null;
    });
  }
  return binary;
}

async function whenRunning(context: AudioContext): Promise<void> {
  if (context.state === "running") return;
  let timer: ReturnType<typeof setTimeout> | undefined;
  const timeout = new Promise<never>((_, reject) => {
    timer = setTimeout(
      () => reject(new Error("The browser did not start audio processing.")),
      START_TIMEOUT_MS,
    );
  });
  try {
    await Promise.race([context.resume(), timeout]);
  } finally {
    clearTimeout(timer);
  }
}

/**
 * Removes background noise (typing, fans, traffic, dishes) from a microphone track with RNNoise,
 * running in an AudioWorklet off the main thread:
 *
 *   microphone → AudioContext (48 kHz) → RNNoise worklet → `output` track
 *
 * It adds about 25 ms of fixed delay. The output track stays the same for the reducer's
 * lifetime: `setInput()` switches microphones without touching the peer connections.
 */
export class NoiseReducer {
  /** The cleaned microphone. Stopped by `close()`. */
  readonly output: MediaStreamTrack;
  private source: MediaStreamAudioSourceNode | null = null;
  private failedValue = false;

  private constructor(
    private readonly context: AudioContext,
    private readonly node: RnnoiseWorkletNode,
    destination: MediaStreamAudioDestinationNode,
    private readonly onError: (error: unknown) => void,
  ) {
    this.output = destination.stream.getAudioTracks()[0]!;
    node.addEventListener("processorerror", () => {
      this.failedValue = true;
      this.onError(new Error("The noise reduction processor stopped."));
    });
    // Browsers may suspend audio (Safari when interrupted, e.g. by a phone call): resume it, or
    // the output would go silent.
    context.addEventListener("statechange", () => {
      if (context.state !== "running" && context.state !== "closed")
        void context.resume().catch(() => undefined);
    });
  }

  /**
   * Starts noise reduction for `input`. Rejects when the browser cannot run it (unsupported,
   * files missing, blocked by the CSP, or audio processing not allowed to start).
   * `onError` reports a failure after that; the output is then silent.
   */
  static async create(
    input: MediaStreamTrack,
    assets: NoiseReducerAssets,
    onError: (error: unknown) => void,
  ): Promise<NoiseReducer> {
    if (!isNoiseReductionSupported())
      throw new Error("This browser cannot reduce background noise.");
    const library = await loadLibrary();
    const wasmBinary = await loadBinary(assets);
    const context = new AudioContext({ sampleRate: SAMPLE_RATE, latencyHint: "interactive" });
    try {
      await context.audioWorklet.addModule(assets.workletUrl);
      const node = new library.RnnoiseWorkletNode(context, { maxChannels: 1, wasmBinary });
      // Voice is mono: mix a stereo microphone down instead of cleaning only its first channel.
      node.channelCount = 1;
      node.channelCountMode = "explicit";
      const destination = new MediaStreamAudioDestinationNode(context, { channelCount: 1 });
      node.connect(destination);
      const reducer = new NoiseReducer(context, node, destination, onError);
      reducer.setInput(input);
      await whenRunning(context);
      return reducer;
    } catch (error) {
      void context.close().catch(() => undefined);
      throw error;
    }
  }

  /** The processor stopped working (`onError` was called). */
  get failed(): boolean {
    return this.failedValue;
  }

  /** Cleans another microphone track from now on (a device switch). Throws if it can't. */
  setInput(track: MediaStreamTrack): void {
    this.source?.disconnect();
    this.source = null;
    const source = new MediaStreamAudioSourceNode(this.context, {
      mediaStream: new MediaStream([track]),
    });
    source.connect(this.node);
    this.source = source;
  }

  /** Stops the output track and releases the audio graph. Does not stop the input track. */
  close(): void {
    this.source?.disconnect();
    this.source = null;
    this.node.destroy();
    this.node.disconnect();
    this.output.stop();
    void this.context.close().catch(() => undefined);
  }
}
