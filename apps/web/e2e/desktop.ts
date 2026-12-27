import { spawn, type ChildProcess } from "node:child_process";
import { createInterface, type Interface } from "node:readline";
import { expect, type Locator, type Page } from "@playwright/test";

// The web app in Chrome and the desktop app in one room. The desktop side is its real room and
// media code without a window (apps/desktop/crates/vibe-media/examples/peer.rs), with test
// pictures and tones instead of devices. Skipped unless it was built:
//
//   cargo build -p vibe-media --example peer        (in apps/desktop)
//   VIBE_DESKTOP_PEER=<its path> pnpm test:e2e desktop
export const PEER = process.env.VIBE_DESKTOP_PEER;
export const WEB_URL = `http://localhost:${process.env.E2E_WEB_PORT ?? 3100}`;
const SERVER_URL = `http://localhost:${process.env.E2E_SERVER_PORT ?? 4100}`;

/** Frequencies, in Hz, of what the desktop app shares and says, and of what the browser shares. */
export const DESKTOP_FILM = 440;
export const DESKTOP_VOICE = 700;
export const BROWSER_FILM = 1_300;
/** The colour in the top left corner of both sides' test pictures. */
export const PATCH = [200, 60, 40];

export interface Seen {
  showing: boolean;
  changes: number;
  frames: number;
  size: [number, number];
  colour: [number, number, number];
}
export interface Report {
  status: string;
  /** In the room: "screen" or "netflix", who is the host, and its settings. */
  mode: string | null;
  host: string | null;
  settings: { max_participants: number; locked: boolean; host_only_controls: boolean } | null;
  /** Everyone's id by name, for requests about them. */
  ids: Record<string, string>;
  people: string[];
  chat: string[];
  sharing: boolean;
  /** Whose share runs, and from which of their clients. */
  presenter: {
    session: string;
    name: string;
    client: "web" | "extension";
    audio: boolean;
  } | null;
  playback: {
    title: string | null;
    playing: boolean;
    /** Now, in seconds. */
    position: number;
    revision: number;
    /** Whose player is ready. */
    ready: string[];
  } | null;
  /** Who has a browser extension connected. */
  extensions: string[];
  film: { phase: string; eye: Seen; tone: number; own_voice: number; stats: string } | null;
  members: Array<{
    name: string | null;
    phase: string;
    /** Reached over the call server, not directly. */
    by_server: boolean;
    audio: boolean;
    video: boolean;
    /** Its pictures do not come now, though the camera is on. */
    paused: boolean;
    /** Lets others take photos of them. */
    photos: boolean;
    eye: Seen;
    loudness: number;
    own_film: number;
  }>;
  /** Who took a photo of this person last, and how many were taken in this call. */
  photographed: { by: string | null; times: number } | null;
  sent: string;
  devices: number;
}
/** A photo that the desktop app took, or why there is none. */
export interface Photo {
  failed?: string;
  size?: [number, number];
  /** What the other side said about it before it came. */
  said?: [number, number];
  colour?: number[];
}

export class Desktop {
  private readonly process: ChildProcess;
  private readonly lines: Interface;
  private readonly waiting: Array<(answer: string) => void> = [];

  constructor(server = SERVER_URL) {
    this.process = spawn(PEER!, [WEB_URL, server], { stdio: ["pipe", "pipe", "inherit"] });
    this.lines = createInterface({ input: this.process.stdout! });
    this.lines.on("line", (line) => this.waiting.shift()?.(line));
    this.process.on("exit", () => this.waiting.splice(0).forEach((done) => done("null")));
  }

  async do<T = unknown>(command: string): Promise<T> {
    const answer = new Promise<string>((resolve) => this.waiting.push(resolve));
    this.process.stdin!.write(`${command}\n`);
    const value = JSON.parse(await answer) as (T & { error?: string }) | null;
    if (!value) throw new Error(`The desktop app ended during "${command}"`);
    if (value.error) throw new Error(`"${command}": ${value.error}`);
    return value;
  }

  /** Asks the server for something, as the app's own controls do. */
  async ask<T = unknown>(event: string, payload: unknown): Promise<T> {
    const { answer } = await this.do<{ answer: T }>(`ask ${event} ${JSON.stringify(payload)}`);
    return answer;
  }

  report() {
    return this.do<Report>("report");
  }

  /** Polls the report until `check` holds. */
  async until(what: string, check: (report: Report) => boolean, timeout = 20_000) {
    let last: Report | undefined;
    await expect
      .poll(async () => check((last = await this.report())), { message: what, timeout })
      .toBe(true)
      .catch((error: Error) => {
        throw new Error(`${error.message}\n${JSON.stringify(last, null, 1)}`);
      });
    return last!;
  }

  /** New pictures, told apart by the numbers in them. */
  async seesMotion(what: string, eye: (report: Report) => Seen | undefined, field: keyof Seen) {
    const count = (report: Report) => Number(eye(report)?.[field] ?? 0);
    const before = count(await this.report());
    return this.until(what, (report) => count(report) >= before + 10);
  }

  close() {
    this.process.kill();
  }
}

/** Shares a canvas with the frame number as black and white blocks, and a tone. */
export async function shareTestPicture(
  page: Page,
  width: number,
  height: number,
  { tone = BROWSER_FILM, patch = PATCH } = {},
) {
  await page.addInitScript(
    ([width, height, frequency, patch]) => {
      navigator.mediaDevices.getDisplayMedia = async () => {
        const canvas = document.createElement("canvas");
        canvas.width = width;
        canvas.height = height;
        const context = canvas.getContext("2d")!;
        let number = 0;
        setInterval(() => {
          number = (number + 1) % 65_536;
          context.fillStyle = `hsl(${number % 360} 40% 50%)`;
          context.fillRect(0, 0, width, height);
          context.fillStyle = `rgb(${patch.join(" ")})`;
          context.fillRect(0, 0, width / 8, height / 8);
          for (let bit = 0; bit < 16; bit++) {
            context.fillStyle = (number >> bit) & 1 ? "white" : "black";
            context.fillRect((bit * width) / 16, height - height / 12, width / 16, height / 12);
          }
        }, 1_000 / 30);
        const sound = new AudioContext();
        const tone = sound.createOscillator();
        tone.frequency.value = frequency;
        const volume = sound.createGain();
        volume.gain.value = 0.25;
        const out = sound.createMediaStreamDestination();
        tone.connect(volume).connect(out);
        tone.start();
        const stream = canvas.captureStream(30);
        stream.addTrack(out.stream.getAudioTracks()[0]!);
        return stream;
      };
    },
    [width, height, tone, patch] as const,
  );
}

/** What a video element shows now: the number and the colour of the corner. */
export function look(video: Locator) {
  return video.evaluate((element: HTMLVideoElement) => {
    const { videoWidth: width, videoHeight: height } = element;
    if (!width) return null;
    const canvas = new OffscreenCanvas(width, height);
    const context = canvas.getContext("2d")!;
    context.drawImage(element, 0, 0);
    const at = (x: number, y: number) => [...context.getImageData(x, y, 1, 1).data.slice(0, 3)];
    let number = 0;
    for (let bit = 0; bit < 16; bit++) {
      const [red = 0] = at(Math.floor(((bit + 0.5) * width) / 16), height - height / 24 - 1);
      if (red > 180) number |= 1 << bit;
      else if (red > 70) return null; // Neither black nor white: not our picture.
    }
    return { number, width, height, colour: at(width / 16, height / 16) };
  });
}

export async function seesNewPictures(video: Locator) {
  const numbers = new Set<number>();
  await expect
    .poll(async () => numbers.add((await look(video))?.number ?? -1).size, { timeout: 20_000 })
    .toBeGreaterThan(5);
}

/** How strong each frequency is in what an element plays, in decibels. */
export function hear(element: Locator, frequencies: number[]) {
  return element.evaluate(async (media: HTMLMediaElement, frequencies) => {
    const context = new AudioContext();
    const analyser = context.createAnalyser();
    analyser.fftSize = 8_192;
    const [track] = (media.srcObject as MediaStream | null)?.getAudioTracks() ?? [];
    if (!track) return frequencies.map(() => -Infinity);
    context.createMediaStreamSource(new MediaStream([track])).connect(analyser);
    await new Promise((resolve) => setTimeout(resolve, 600));
    const bins = new Float32Array(analyser.frequencyBinCount);
    analyser.getFloatFrequencyData(bins);
    const width = context.sampleRate / analyser.fftSize;
    await context.close();
    return frequencies.map((f) => bins[Math.round(f / width)] ?? -Infinity);
  }, frequencies);
}

/**
 * Not exact: Chrome sends canvases with a full range of brightness, which the desktop app is not
 * told. (Real tab capture arrived as 200,60,40.) A wrong colour matrix is off by more than this.
 */
export function expectColour(actual: number[]) {
  for (const [index, value] of PATCH.entries())
    expect(Math.abs((actual[index] ?? 0) - value), `${actual} is not ${PATCH}`).toBeLessThan(16);
}
