import { spawn, execFileSync } from "node:child_process";
import { randomBytes } from "node:crypto";
import { mkdirSync, writeFileSync } from "node:fs";
import { createInterface } from "node:readline";
import { setTimeout as sleep } from "node:timers/promises";
import { parseArgs } from "node:util";
import { join } from "node:path";

const { values: opts } = parseArgs({
  options: {
    versions: { type: "string", default: "a,b,c" },
    profile: { type: "string", default: "comparison" },
    repeats: { type: "string", default: "1" },
    start: { type: "string", default: "1" },
    out: { type: "string", default: "test-results/call-lab" },
    "skip-build": { type: "boolean" },
  },
});
const versions = opts.versions.split(",");
const refs = {
  a: "ba0d411d0a2831c0c6352c4ef58a74bf31457f05",
  b: "1297a1a89a50c87fb63964a9979c5f638433a9d2",
  c: "workspace",
};
const clean = [30000, 5, 0, 0, 100];
// Phase duration in seconds, then sender egress in kbps, one-way delay and
// jitter in ms, loss percentage, queue bound in packets. One impairment per path.
const burst = [500, 25, 5, 25, 15];
const profiles = {
  healthy: [[30, clean]],
  bursts: [
    [2, burst],
    [8, clean],
    [2, burst],
    [8, clean],
    [2, burst],
    [20, clean],
  ],
  weak: [
    [30, [250, 60, 15, 3, 10]],
    [25, clean],
  ],
  outage: [
    [5, [250, 60, 5, 100, 10]],
    [25, clean],
  ],
  dynamic: [
    [20, clean],
    [25, [500, 40, 5, 0, 14]],
    [25, [500, 40, 5, 5, 14]],
    [25, [150, 60, 10, 5, 8]],
    [5, [150, 60, 5, 100, 8]],
    [25, [500, 40, 5, 2, 14]],
    [75, clean],
  ],
};
profiles.comparison = [[20, clean], ...profiles.bursts.slice(0, -1), [26, clean]];
profiles.reverse = profiles.comparison;
// A sustained marginal link between clean periods.
const marginal = (link) => [
  [15, clean],
  [90, link],
  [20, clean],
];
profiles.upload1000 = marginal([1000, 20, 0, 0, 30]);
profiles.upload600 = marginal([600, 20, 0, 0, 20]);
profiles.upload300 = marginal([300, 30, 0, 0, 12]);
profiles.upload90 = marginal([90, 40, 0, 0, 8]);
profiles.random3 = marginal([30000, 20, 0, 3, 100]);
profiles.random6 = marginal([30000, 20, 0, 6, 100]);
const selected = opts.profile === "all" ? Object.keys(profiles) : opts.profile.split(",");
const repeats = Number(opts.repeats);
if (
  !Number.isSafeInteger(Number(opts.start)) ||
  Number(opts.start) < 1 ||
  !Number.isSafeInteger(repeats) ||
  repeats < 1 ||
  versions.some((v) => !Object.hasOwn(refs, v)) ||
  selected.some((p) => !Object.hasOwn(profiles, p))
)
  throw Error("Invalid profile, repeat count or version");
const root = join(import.meta.dirname, "../..");
process.chdir(root);
mkdirSync(opts.out, { recursive: true });
const docker = (...args) =>
  execFileSync("docker", args, { encoding: "utf8", timeout: 30000 }).trim();
const build = (args, input) =>
  execFileSync("docker", ["build", ...args], { input, stdio: ["pipe", "inherit", "inherit"] });
const callerImage = "vibe-lab:caller";
if (!opts["skip-build"]) {
  build(["-t", callerImage, "infrastructure/call-lab"]);
  for (const version of versions) {
    const tar =
      version === "c"
        ? undefined
        : execFileSync("git", ["archive", refs[version]], { maxBuffer: 128 * 1024 * 1024 });
    build(
      ["-t", "vibe-lab:" + version, "-f", "infrastructure/docker/Dockerfile", tar ? "-" : "."],
      tar,
    );
  }
}
function client(name, network) {
  const child = spawn(
    "docker",
    [
      "run",
      "--rm",
      "-i",
      "--init",
      "--name",
      name,
      "--network",
      network,
      "--shm-size=768m",
      "-v",
      join(import.meta.dirname, "caller.mjs") + ":/lab/caller.mjs:ro",
      callerImage,
      "node",
      "caller.mjs",
    ],
    { stdio: ["pipe", "pipe", "inherit"] },
  );
  const lines = createInterface({ input: child.stdout })[Symbol.asyncIterator]();
  async function request(cmd, extra = {}) {
    child.stdin.write(JSON.stringify({ cmd, ...extra }) + "\n");
    const line = await lines.next();
    if (line.done) throw Error(name + " stopped unexpectedly");
    const { error, result } = JSON.parse(line.value);
    if (error) throw Error(error);
    return result;
  }
  return { name, request, child };
}
function shape(peer, [kbps, ms, jitter, loss, limit]) {
  docker(
    "exec",
    peer.name + "-tc",
    "tc",
    "qdisc",
    "replace",
    "dev",
    "eth0",
    "root",
    "handle",
    "1:",
    "netem",
    "limit",
    String(limit),
    "delay",
    ms + "ms",
    jitter + "ms",
    "loss",
    "random",
    loss + "%",
    "rate",
    kbps + "kbit",
  );
}
function counters(peer) {
  const [q] = JSON.parse(
    docker("exec", peer.name + "-tc", "tc", "-s", "-j", "qdisc", "show", "dev", "eth0"),
  );
  if (q?.kind !== "netem") throw Error("Missing netem queue");
  return q;
}
let interrupted = false;
for (const signal of ["SIGINT", "SIGTERM"])
  process.on(signal, () => {
    interrupted = true;
  });
async function trial(version, profile, repeat) {
  const id = "vibelab-" + randomBytes(5).toString("hex");
  const tag = "vibe-lab:" + version;
  const image = (tag) => docker("image", "inspect", tag, "--format", "{{.Id}}");
  const data = {
    version,
    ref: refs[version],
    image: image(tag),
    caller: image(callerImage),
    profile,
    repeat,
    at: new Date().toISOString(),
    phases: [],
    samples: [],
  };
  const label = [profile, repeat, version].join("-");
  console.log("Starting", label);
  docker("network", "create", "--internal", id);
  const peers = [];
  try {
    docker(
      "run",
      "--rm",
      "-d",
      "--name",
      id + "-app",
      "--network",
      id,
      "--network-alias",
      "vibe.test",
      "-e",
      "PUBLIC_WEB_URL=http://vibe.test:3000",
      "-e",
      "PUBLIC_SOCKET_URL=http://vibe.test:3000",
      "-e",
      "SESSION_SECRET=" + randomBytes(32).toString("hex"),
      tag,
    );
    const names = ["Alice", "Bob"];
    for (const name of names) peers.push(client(id + "-" + name.toLowerCase(), id));
    const setup = await peers[0].request("setup", { name: names[0] });
    data.chromium = setup.chromium;
    await peers[1].request("setup", { name: names[1], room: setup.room });
    for (const p of peers) {
      docker(
        "run",
        "--rm",
        "-d",
        "--name",
        p.name + "-tc",
        "--network",
        "container:" + p.name,
        "--user",
        "0",
        "--cap-add",
        "NET_ADMIN",
        callerImage,
        "sleep",
        "900",
      );
      shape(p, clean);
    }
    const read = () => Promise.all(peers.map((p) => p.request("read")));
    await peers[0].request("join");
    const started = performance.now();
    await peers[1].request("join");
    while (true) {
      const rows = await read();
      if (
        rows.every(
          (r, i) =>
            r.videos[names[1 - i]]?.frames >= 3 &&
            r.tracks.some((t) => t.kind === "audio" && t.totalSamplesReceived > 0),
        )
      )
        break;
      if (performance.now() - started > 22000)
        throw Error("No two-way media: " + JSON.stringify(rows));
      await sleep(100);
    }
    data.joinMs = Math.round(performance.now() - started);
    await sleep(8000);
    const initial = await read();
    if (initial.some((p) => !p.paths.some((path) => path.protocol === "udp")))
      throw Error("Expected UDP peers");
    const shapedPeer = peers[profile === "reverse" ? 1 : 0];
    const start = performance.now();
    data.samples.push({ ms: 0, peers: initial });
    let tick = 0;
    for (const [duration, link] of profiles[profile]) {
      if (link !== clean || profile !== "healthy") shape(shapedPeer, link);
      const phase = {
        startMs: Math.round(performance.now() - start),
        duration,
        link,
        before: counters(shapedPeer),
      };
      data.phases.push(phase);
      for (let i = 0; i < duration; i++) {
        if (interrupted) throw Error("Stopped");
        await sleep(Math.max(0, start + 1000 * ++tick - performance.now()));
        const rows = await read();
        data.samples.push({ ms: Math.round(performance.now() - start), peers: rows });
        if (i === 0 || i === duration - 1 || tick % 5 === 0)
          console.log(
            label,
            tick,
            link[0] + "kbps",
            link[3] + "%",
            rows.map((r, i) => [
              r.encoders[0]?.active,
              r.encoders[0]?.maxBitrate,
              r.videos[names[1 - i]]?.height,
            ]),
          );
      }
      phase.after = counters(shapedPeer);
    }
    if (!data.phases.some((p) => p.after.packets > p.before.packets))
      throw Error("No shaped traffic");
    if (data.phases.some((p) => p.link[3] >= 10 && p.after.drops <= p.before.drops))
      throw Error("Missing packet drops");
    writeFileSync(join(opts.out, label + ".json"), JSON.stringify(data) + "\n");
  } catch (error) {
    console.error(docker("logs", "--tail", "8", id + "-app"));
    throw error;
  } finally {
    for (const p of peers) p.child.stdin.end();
    const names = [...peers.map((p) => p.name + "-tc"), ...peers.map((p) => p.name), id + "-app"];
    try {
      docker("rm", "-f", ...names);
    } finally {
      docker("network", "rm", id);
    }
  }
}
for (let n = 0; n < repeats; n++)
  for (const profile of selected)
    for (const version of [
      ...versions.slice(n % versions.length),
      ...versions.slice(0, n % versions.length),
    ]) {
      if (interrupted) throw Error("Stopped");
      await trial(version, profile, n + Number(opts.start));
    }
execFileSync(process.execPath, [join(import.meta.dirname, "report.mjs"), opts.out], {
  stdio: "inherit",
});
