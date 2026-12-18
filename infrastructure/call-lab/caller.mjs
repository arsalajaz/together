// Runs inside one unprivileged browser container. Control stays on stdin/stdout,
// completely separate from the network being impaired.
import { readFileSync } from "node:fs";
import { createInterface } from "node:readline";
import { chromium } from "playwright-core";

const origin = "http://vibe.test:3000";
const browser = await chromium.launch({
  executablePath: "/usr/bin/chromium",
  args: [
    "--use-fake-device-for-media-stream",
    "--use-fake-ui-for-media-stream",
    "--use-file-for-fake-video-capture=/lab/camera.y4m",
    "--use-file-for-fake-audio-capture=/lab/speech.wav",
    "--autoplay-policy=no-user-gesture-required",
    "--auto-select-desktop-capture-source=Entire screen",
    "--unsafely-treat-insecure-origin-as-secure=" + origin,
  ],
});
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
page.setDefaultTimeout(18000);
page.on("pageerror", (e) => console.error(e.message));
const testId = (id) => page.getByTestId(id);
await page.addInitScript(() => {
  // Observe the same browser APIs for every build. Never alter a report or SDP.
  const pcs = new Set();
  window.RTCPeerConnection = new Proxy(window.RTCPeerConnection, {
    construct(target, args) {
      const pc = Reflect.construct(target, args);
      pcs.add(pc);
      return pc;
    },
  });
  const watched = new WeakSet();
  const rendered = new Map();
  const tiles = () => [
    ...document.querySelectorAll('[data-testid="call-tile"][data-self="false"]'),
  ];
  function observe() {
    for (const tile of tiles()) {
      const name = tile.dataset.participantName;
      const video = tile.querySelector("video");
      if (!video || watched.has(video)) continue;
      watched.add(video);
      const frame = () => {
        if (!video.isConnected) return;
        rendered.set(name, (rendered.get(name) ?? 0) + 1);
        video.requestVideoFrameCallback(frame);
      };
      video.requestVideoFrameCallback(frame);
    }
  }
  new MutationObserver(observe).observe(document, { childList: true, subtree: true });
  window.readMedia = async () => {
    const tracks = [];
    const encoders = [];
    const paths = [];
    for (const pc of pcs) {
      if (pc.connectionState === "closed") continue;
      const stats = await pc.getStats();
      for (const entry of stats.values()) {
        if (entry.type === "transport") {
          const pair = stats.get(entry.selectedCandidatePairId);
          if (pair) {
            const local = stats.get(pair.localCandidateId);
            paths.push({
              protocol: local?.protocol,
              type: local?.candidateType,
              rtt: pair.currentRoundTripTime,
              available: pair.availableOutgoingBitrate,
            });
          }
        }
        if (entry.type === "inbound-rtp") {
          const {
            id,
            kind,
            framesDecoded,
            frameHeight,
            framesPerSecond,
            totalFreezesDuration,
            packetsReceived,
            packetsLost,
            bytesReceived,
            totalSamplesReceived,
            concealedSamples,
            silentConcealedSamples,
            jitterBufferDelay,
            jitterBufferEmittedCount,
            totalAudioEnergy,
          } = entry;
          tracks.push({
            id,
            kind,
            framesDecoded,
            frameHeight,
            framesPerSecond,
            totalFreezesDuration,
            packetsReceived,
            packetsLost,
            bytesReceived,
            totalSamplesReceived,
            concealedSamples,
            silentConcealedSamples,
            jitterBufferDelay,
            jitterBufferEmittedCount,
            totalAudioEnergy,
          });
        }
      }
      for (const sender of pc.getSenders()) {
        if (sender.track?.kind !== "video") continue;
        for (const {
          active,
          maxBitrate,
          maxFramerate,
          scaleResolutionDownBy,
        } of sender.getParameters().encodings)
          encoders.push({ active, maxBitrate, maxFramerate, scaleResolutionDownBy });
      }
    }
    const videos = {};
    for (const tile of tiles()) {
      const name = tile.dataset.participantName;
      videos[name] = {
        frames: rendered.get(name) ?? 0,
        visible: tile.dataset.video === "true",
        height: tile.querySelector("video")?.videoHeight ?? 0,
        via: tile.dataset.via,
      };
    }
    return {
      videos,
      paths,
      tracks,
      encoders,
      warning: document.querySelector('[data-testid="call-network-notice"]')?.textContent ?? null,
    };
  };
});

async function handle({ cmd, name, room }) {
  if (cmd === "setup") {
    await page.goto(origin + (room ? "/room/" + room : "/"), { waitUntil: "domcontentloaded" });
    await testId(room ? "join-name-input" : "display-name-input").fill(name);
    await testId(room ? "join-submit" : "create-room").click();
    await testId("room").waitFor();
    return { room: new URL(page.url()).pathname.split("/").pop(), chromium: browser.version() };
  }
  if (cmd === "join") {
    await testId("join-call").click();
    await page.locator('[data-testid="call-lobby-mic"][data-on="true"]').waitFor();
    await testId("call-lobby-camera").click();
    await page.locator('[data-testid="call-lobby-camera"][data-on="true"]').waitFor();
    await testId("call-lobby-join").click();
    await testId("call-stage").waitFor();
    return true;
  }
  if (cmd === "share") {
    await testId("call-present").click();
    return true;
  }
  if (cmd === "read") {
    const data = await page.evaluate(() => window.readMedia());
    const cpu = readFileSync("/sys/fs/cgroup/cpu.stat", "utf8").match(/usage_usec (\d+)/);
    return { ...data, cpuUs: Number(cpu[1]) };
  }
  throw Error("Unknown command");
}
for await (const line of createInterface({ input: process.stdin })) {
  try {
    process.stdout.write(JSON.stringify({ result: await handle(JSON.parse(line)) }) + "\n");
  } catch (error) {
    const detail = await page
      .locator("body")
      .innerText({ timeout: 1000 })
      .catch(() => "");
    process.stdout.write(
      JSON.stringify({ error: String(error) + " " + detail.slice(0, 500) }) + "\n",
    );
  }
}
await browser.close();
