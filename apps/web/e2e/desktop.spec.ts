import { spawn, type ChildProcess } from "node:child_process";
import { createInterface, type Interface } from "node:readline";
import { expect, type Locator, type Page } from "@playwright/test";
import {
  createRoom,
  expectHearingSomeone,
  expectSeeing,
  joinCall,
  joinRoom,
  openPeople,
  participants,
  test,
  tile,
} from "./helpers";

// The web app in Chrome and the desktop app in one room. The desktop side is its real room and
// media code without a window (apps/desktop/crates/vibe-media/examples/peer.rs), with test
// pictures and tones instead of devices. Skipped unless it was built:
//
//   cargo build -p vibe-media --example peer        (in apps/desktop)
//   VIBE_DESKTOP_PEER=<its path> pnpm test:e2e desktop
const PEER = process.env.VIBE_DESKTOP_PEER;
const WEB_URL = `http://localhost:${process.env.E2E_WEB_PORT ?? 3100}`;
const SERVER_URL = `http://localhost:${process.env.E2E_SERVER_PORT ?? 4100}`;

/** Frequencies, in Hz, of what the desktop app shares and says, and of what the browser shares. */
const DESKTOP_FILM = 440;
const DESKTOP_VOICE = 700;
const BROWSER_FILM = 1_300;
/** The colour in the top left corner of both sides' test pictures. */
const PATCH = [200, 60, 40];

interface Seen {
  showing: boolean;
  changes: number;
  frames: number;
  size: [number, number];
  colour: [number, number, number];
}
interface Report {
  status: string;
  people: string[];
  chat: string[];
  sharing: boolean;
  film: { phase: string; eye: Seen; tone: number; own_voice: number; stats: string } | null;
  members: Array<{
    phase: string;
    audio: boolean;
    video: boolean;
    eye: Seen;
    loudness: number;
    own_film: number;
  }>;
  sent: string;
  devices: number;
}

class Desktop {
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
async function shareTestPicture(page: Page, width: number, height: number) {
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
    [width, height, BROWSER_FILM, PATCH] as const,
  );
}

/** What a video element shows now: the number and the colour of the corner. */
function look(video: Locator) {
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

async function seesNewPictures(video: Locator) {
  const numbers = new Set<number>();
  await expect
    .poll(async () => numbers.add((await look(video))?.number ?? -1).size, { timeout: 20_000 })
    .toBeGreaterThan(5);
}

/** How strong each frequency is in what an element plays, in decibels. */
function hear(element: Locator, frequencies: number[]) {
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
function expectColour(actual: number[]) {
  for (const [index, value] of PATCH.entries())
    expect(Math.abs((actual[index] ?? 0) - value), `${actual} is not ${PATCH}`).toBeLessThan(16);
}

test.describe("the desktop app", () => {
  test.skip(!PEER, "Set VIBE_DESKTOP_PEER to the built desktop peer");
  let desktop: Desktop;
  test.beforeEach(() => {
    desktop = new Desktop();
  });
  test.afterEach(() => desktop.close());

  test("shares a room and its chat, over the website's own address", async ({ page }) => {
    // Through the Next.js proxy, as in production, where only the website is public.
    const proxied = new Desktop(WEB_URL);
    try {
      const { invitation } = await proxied.do<{ invitation: string }>("create Dora");
      await joinRoom(page, invitation.split("/").pop()!, "Bob");
      await openPeople(page);
      await expect(participants(page)).toHaveCount(2);
      await proxied.do("chat hello from the desktop");
      await page.getByTestId("chat-toggle").click();
      await expect(page.getByTestId("chat-message")).toContainText(["hello from the desktop"]);
      await page.getByTestId("chat-input").fill("hello from the browser");
      await page.keyboard.press("Enter");
      await proxied.until("the answer arrives", (r) => r.chat.length === 2);

      await proxied.do("interrupt");
      await proxied.until("it is back", (r) => r.status === "Connected" && r.people.length === 2);
      await proxied.do("chat back again");
      const report = await proxied.until("everything once", (r) => r.chat.length === 3);
      expect(report.chat).toEqual([
        "hello from the desktop",
        "hello from the browser",
        "back again",
      ]);
      await openPeople(page);
      await expect(participants(page)).toHaveCount(2);
      await proxied.do("leave");
      await expect(participants(page)).toHaveCount(1);
    } finally {
      proxied.close();
    }
  });

  for (const [width, height] of [
    [1280, 720],
    [640, 360],
  ] as const) {
    test(`shows and plays a browser's ${height}p share`, async ({ page }) => {
      await shareTestPicture(page, width, height);
      const roomId = await createRoom(page, "Alice");
      await desktop.do(`join ${WEB_URL}/room/${roomId} Dora`);
      await page.getByTestId("share-screen").click();
      await desktop.do("watch");
      const film = (r: Report) => r.film?.eye;
      await desktop.seesMotion("new pictures", film, "changes");
      const report = await desktop.until("its sound", (r) => r.film!.tone > 0.05);
      expectColour(report.film!.eye.colour);
      console.log(
        `${height}p from Chrome: colour ${report.film!.eye.colour}, ${report.film!.stats}`,
      );

      // Stopped and started again: the old picture goes, a new one comes.
      await page.getByTestId("stop-sharing").click();
      await desktop.until("nothing is left", (r) => !r.film!.eye.showing && !r.sharing);
      await page.getByTestId("share-screen").click();
      await desktop.do("watch");
      await desktop.seesMotion("the second share", film, "changes");
    });
  }

  test("is served when it joins after the share started", async ({ page }) => {
    await shareTestPicture(page, 1280, 720);
    const roomId = await createRoom(page, "Alice");
    await page.getByTestId("share-screen").click();
    await expect(page.getByTestId("presenter-view")).toBeVisible();
    await desktop.do(`join ${WEB_URL}/room/${roomId} Dora`);
    await desktop.do("watch");
    await desktop.seesMotion("new pictures", (r) => r.film?.eye, "changes");
    await desktop.do("interrupt");
    await desktop.seesMotion("still, after a lost connection", (r) => r.film?.eye, "changes");
  });

  test("shares its picture and sound with a browser", async ({ page }) => {
    const { invitation } = await desktop.do<{ invitation: string }>("create Dora");
    await joinRoom(page, invitation.split("/").pop()!, "Bob");
    await desktop.do("share 1920 1080 60");
    const video = page.getByTestId("remote-video");
    await seesNewPictures(video);
    await expect.poll(async () => (await look(video))?.height, { timeout: 20_000 }).toBe(1080);
    const seen = (await look(video))!;
    console.log(`1080p in Chrome: colour ${seen.colour}`);
    expectColour(seen.colour);
    const [film = -Infinity, other = 0] = await hear(video, [DESKTOP_FILM, BROWSER_FILM]);
    expect(film).toBeGreaterThan(-40);
    expect(other).toBeLessThan(film - 30);

    // The page can reload, and it ends for both.
    await page.reload();
    await seesNewPictures(video);
    const speed = await video.evaluate(async (element: HTMLVideoElement) => {
      const count = () => element.getVideoPlaybackQuality().totalVideoFrames;
      const before = count();
      await new Promise((resolve) => setTimeout(resolve, 2_000));
      return (count() - before) / 2;
    });
    console.log(`1080p60 in Chrome: ${speed} frames per second; ${(await desktop.report()).sent}`);
    expect(speed).toBeGreaterThan(24);
    await desktop.do("stop");
    expect((await desktop.report()).devices).toBe(0);
    await expect(page.getByTestId("stream-viewer")).toHaveCount(0);
  });

  test("talks to a browser, with cameras, while a film runs", async ({ page }) => {
    await shareTestPicture(page, 1280, 720);
    const roomId = await createRoom(page, "Alice");
    await desktop.do(`join ${WEB_URL}/room/${roomId} Dora`);
    await joinCall(page);
    await desktop.do("call");
    await desktop.do("camera on");
    await expectSeeing(page, "Dora");
    await expectHearingSomeone(page);
    const voice = page.getByTestId("call-audio").first();
    const [spoken = -Infinity] = await hear(voice, [DESKTOP_VOICE]);
    expect(spoken).toBeGreaterThan(-60);
    const alice = (r: Report) => r.members[0]?.eye;
    await desktop.seesMotion("Alice's camera", alice, "frames");
    await desktop.until("Alice's voice (Chrome's beep)", (r) => r.members[0]!.loudness > 0.02);

    // Now the browser shares, then the desktop app takes over. The call goes on.
    await page.getByTestId("call-present").click();
    await desktop.do("watch");
    await desktop.seesMotion("the film", (r) => r.film?.eye, "changes");
    const during = await desktop.until("its sound", (r) => r.film!.tone > 0.05);
    expect(during.film!.own_voice).toBeLessThan(0.002);
    await page.getByTestId("stop-sharing").click();
    await desktop.until("the film ended", (r) => !r.sharing);
    await desktop.do("share 1280 720 30");
    const video = page.getByTestId("remote-video");
    await seesNewPictures(video);
    const [film = -Infinity, leaked = 0] = await hear(video, [DESKTOP_FILM, DESKTOP_VOICE]);
    expect(film).toBeGreaterThan(-40);
    expect(leaked, "the voice is not part of the film").toBeLessThan(film - 40);
    await desktop.seesMotion("Alice's camera goes on", alice, "frames");

    // Microphone and camera off, then goodbye. The film stays.
    await desktop.do("microphone off");
    await desktop.do("camera off");
    await expect(tile(page, "Dora")).toHaveAttribute("data-video", "false");
    await desktop.do("hang-up");
    await expect(tile(page, "Dora")).toHaveCount(0);
    await seesNewPictures(video);
    await desktop.do("leave");
    await expect(video).toHaveCount(0);
    expect((await desktop.report()).devices).toBe(0);
  });
});
