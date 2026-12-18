import { test } from "node:test";
import assert from "node:assert/strict";
import { summarize, median } from "./metrics.mjs";
import { comparison } from "./checks.mjs";

function sample(second, frames, paused = false) {
  return {
    ms: second * 1000,
    peers: [
      { encoders: [{ active: !paused, maxBitrate: paused ? 35000 : 1500000 }] },
      {
        videos: paused ? {} : { Alice: { frames, height: 360, visible: true } },
        tracks: [
          {
            id: "mic",
            kind: "audio",
            packetsReceived: second * 50,
            totalSamplesReceived: second * 48000,
            concealedSamples: second * 480,
            jitterBufferDelay: second * 960,
            jitterBufferEmittedCount: second * 48000,
          },
          { id: "cam", kind: "video", framesDecoded: second * 30 },
        ],
        cpuUs: second * 250000,
      },
    ],
  };
}

test("separates the healthy window, disabled encoder and an enabled but stalled video", () => {
  const result = summarize({
    samples: [
      sample(0, 0),
      sample(1, 30),
      sample(2, 30),
      sample(3, 30, true),
      sample(4, 30, true),
      sample(5, 6),
    ],
    phases: [
      { link: [30000, 5, 0, 0], duration: 1 },
      { link: [500, 20, 0, 20], duration: 2 },
      { link: [30000, 5, 0, 0], duration: 2 },
    ],
  });
  assert.equal(result.healthy.fps, 30);
  assert.equal(result.impaired.video, 25);
  assert.equal(result.impaired.longest, 3);
  assert.equal(result.impaired.hidden, 2);
  assert.equal(result.impaired.disabled, 2);
  assert.equal(result.impaired.decodedFps, 30);
  assert.equal(result.impaired.audio, 100);
  assert.equal(result.impaired.concealment, 1);
  assert.equal(result.impaired.bufferMs, 20);
  assert.equal(result.impaired.cpu, 25);
  assert.equal(result.firstFrame, 2);
  assert.equal(result.fullLimit, 2);
});
test("includes zero samples in medians and reports missing values separately", () => {
  assert.equal(median([null, 0, 2]), 1);
  assert.equal(median([null]), null);
});
test("compares matched builds and evaluates the affected sender when reversed", () => {
  const healthy = { video: 100, audio: 100, fps: 30, decodedFps: 30, height: 540, cpu: 65 };
  const direction = {
    healthy,
    impaired: { ...healthy, disabled: 0, longest: 0, concealment: 1, bufferMs: 40 },
    fullLimit: 1,
  };
  const run = { profile: "reverse", repeat: 1, joinMs: 1000, directions: [direction, direction] };
  const pair = [
    { ...run, version: "a" },
    { ...run, version: "b" },
  ];
  assert.equal(comparison(pair), null);
  const good = comparison([...pair, { ...run, version: "c" }]);
  assert.ok(Object.values(good.checks).every(Boolean));
  const stalled = {
    ...direction,
    impaired: { ...direction.impaired, disabled: 11, longest: 10 },
    fullLimit: null,
  };
  const bad = comparison([...pair, { ...run, version: "c", directions: [direction, stalled] }]);
  assert.equal(bad.builds.c.gap, 10);
  assert.equal(bad.builds.c.paused, 11);
  assert.equal(bad.checks["Camera limit restored after every burst series"], false);
});
