import { median } from "./metrics.mjs";

// Limit these checks to the same clean lead-in and burst schedule. In reverse
// runs the second browser is the sender on the impaired side.
export function comparison(runs) {
  const pairs = new Map();
  for (const run of runs) {
    if (!["comparison", "reverse"].includes(run.profile)) continue;
    const key = run.profile + "-" + run.repeat;
    if (!pairs.has(key)) pairs.set(key, {});
    pairs.get(key)[run.version] = run;
  }
  const matched = [...pairs.values()].filter((p) => p.a && p.b && p.c);
  if (!matched.length) return null;
  const builds = {};
  for (const version of ["a", "b", "c"]) {
    const trials = matched.map((p) => p[version]);
    const affected = trials.map((t) => t.directions[Number(t.profile === "reverse")]);
    const healthy = trials.flatMap((t) => t.directions.map((d) => d.healthy));
    const stress = affected.map((d) => d.impaired);
    const mid = (rows, key) => median(rows.map((r) => r[key]));
    builds[version] = {
      join: mid(trials, "joinMs"),
      fps: mid(healthy, "fps"),
      decoded: mid(healthy, "decodedFps"),
      height: mid(healthy, "height"),
      cpu: mid(healthy, "cpu"),
      videoKbps: mid(healthy, "videoKbps"),
      audioKbps: mid(healthy, "audioKbps"),
      clean: healthy.every(
        (h) => h.video === 100 && h.audio === 100 && !h.hidden && !h.disabled && !h.warnings,
      ),
      video: mid(stress, "video"),
      gap: Math.max(...stress.map((s) => s.longest)),
      audio: mid(stress, "audio"),
      stressFps: mid(stress, "fps"),
      concealment: mid(stress, "concealment"),
      buffer: mid(stress, "bufferMs"),
      paused: stress.reduce((s, r) => s + r.disabled, 0),
      recovery: affected.map((d) => d.fullLimit),
    };
  }
  const { a, c } = builds;
  const checks = {
    "Complete three-build sets": matched.length === pairs.size,
    "Healthy video, audio and warnings": c.clean,
    "Healthy render FPS within 3% or higher": c.fps >= a.fps * 0.97,
    "Healthy decode FPS within 3% or higher": c.decoded >= a.decoded * 0.97,
    "Healthy median height maintained": c.height >= a.height,
    "Median join time within 200 ms or faster": c.join <= a.join + 200,
    "Healthy receiver CPU within 5% or lower": c.cpu <= a.cpu * 1.05,
    "No encoder pause in brief bursts": c.paused === 0,
    "No video gap longer than two samples": c.gap <= 2,
    "Camera limit restored after every burst series": c.recovery.every(Number.isFinite),
    "Audio packets in every stress interval": matched.every((p) =>
      p.c.directions.every((d) => d.impaired.audio === 100),
    ),
  };
  return { trials: matched.length, builds, checks };
}
