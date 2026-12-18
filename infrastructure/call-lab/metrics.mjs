// Differences between successive browser observations. Using submitted frames
// counts a missing tile as unavailable even when a decoder keeps running.
export function timeline(data, source = 0, receiver = 1) {
  const name = ["Alice", "Bob", "Charlie"][source];
  const result = [];
  for (let i = 1; i < data.samples.length; i++) {
    const prev = data.samples[i - 1],
      curr = data.samples[i];
    const from = curr.peers[source],
      to = curr.peers[receiver],
      before = prev.peers[receiver];
    const v = to.videos[name],
      old = before.videos[name];
    const frames = Math.max(0, (v?.frames ?? 0) - (old?.frames ?? 0));
    const ms = curr.ms - prev.ms;
    function delta(field, kind = "audio") {
      return to.tracks
        .filter((t) => t.kind === kind)
        .reduce((total, t) => {
          const last = before.tracks.find((o) => o.id === t.id);
          return (
            total +
            (last && t[field] != null && last[field] != null
              ? Math.max(0, t[field] - last[field])
              : 0)
          );
        }, 0);
    }
    const seconds = ms / 1000;
    result.push({
      tick: i,
      ms,
      frames,
      decoded: delta("framesDecoded", "video"),
      videoBytes: delta("bytesReceived", "video"),
      audioBytes: delta("bytesReceived"),
      fps: frames / seconds,
      height: frames ? (v?.height ?? 0) : 0,
      hidden: !v?.visible,
      disabled: from.encoders.length === 1 && from.encoders[0].active === false,
      warning: !!(from.warning || to.warning),
      ceiling: from.encoders.length === 1 ? from.encoders[0].maxBitrate : null,
      audioPackets: delta("packetsReceived"),
      samples: delta("totalSamplesReceived"),
      concealed: delta("concealedSamples"),
      energy: delta("totalAudioEnergy"),
      delay: delta("jitterBufferDelay"),
      emitted: delta("jitterBufferEmittedCount"),
      cpuUs: to.cpuUs - before.cpuUs,
    });
  }
  return result;
}
export function summary(rows) {
  const sum = (f) => rows.reduce((s, r) => s + f(r), 0);
  const ratio = (n, d) => (d ? n / d : null);
  const percent = (f) => ratio(100 * sum((r) => +f(r)), rows.length);
  let gap = 0,
    longest = 0;
  for (const r of rows) {
    gap = r.frames ? 0 : gap + 1;
    longest = Math.max(longest, gap);
  }
  return {
    n: rows.length,
    video: percent((r) => r.frames > 0),
    longest,
    hidden: sum((r) => +r.hidden),
    disabled: sum((r) => +r.disabled),
    warnings: sum((r) => +r.warning),
    fps: ratio(
      1000 * sum((r) => r.frames),
      sum((r) => r.ms),
    ),
    decodedFps: ratio(
      1000 * sum((r) => r.decoded),
      sum((r) => r.ms),
    ),
    videoKbps: ratio(
      8 * sum((r) => r.videoBytes),
      sum((r) => r.ms),
    ),
    audioKbps: ratio(
      8 * sum((r) => r.audioBytes),
      sum((r) => r.ms),
    ),
    height: ratio(
      sum((r) => r.height),
      rows.length,
    ),
    audio: percent((r) => r.audioPackets > 0),
    energy: percent((r) => r.energy > 0),
    concealment: ratio(
      100 * sum((r) => r.concealed),
      sum((r) => r.samples),
    ),
    bufferMs: ratio(
      1000 * sum((r) => r.delay),
      sum((r) => r.emitted),
    ),
    cpu: ratio(
      sum((r) => r.cpuUs),
      10 * sum((r) => r.ms),
    ),
  };
}

export function summarize(data, source = 0, receiver = 1) {
  const rows = timeline(data, source, receiver);
  const first = data.phases.findIndex((p) => p.link[0] !== 30000 || p.link[3] > 0);
  const start =
    first === -1 ? rows.length : data.phases.slice(0, first).reduce((s, p) => s + p.duration, 0);
  const last = data.phases.at(-1);
  const recovery = first >= 0 && last.link[0] === 30000 ? rows.slice(-last.duration) : [];
  const back = (test) => {
    const index = recovery.findIndex(test);
    return index === -1 ? null : index + 1;
  };
  return {
    healthy: start ? summary(rows.slice(0, start)) : null,
    impaired: start < rows.length ? summary(rows.slice(start)) : null,
    firstFrame: back((r) => r.frames > 0),
    fullLimit: back((r) => r.ceiling === 1500000 && !r.disabled),
    rows,
  };
}

export function median(values) {
  const sorted = values.filter(Number.isFinite).sort((a, b) => a - b);
  if (!sorted.length) return null;
  return (sorted[Math.floor(sorted.length / 2)] + sorted[Math.floor((sorted.length - 1) / 2)]) / 2;
}
