import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { summarize, median } from "./metrics.mjs";
import { comparison } from "./checks.mjs";

const dir = process.argv[2] ?? "test-results/call-lab";
const files = readdirSync(dir)
  .filter((file) => /^[a-z][a-z0-9]*-\d+-[abc]\.json$/.test(file))
  .sort();
if (!files.length) throw Error("No finished trials in " + dir);
const runs = files.map((file) => {
  const d = JSON.parse(readFileSync(join(dir, file), "utf8"));
  const { profile, repeat, version, ref, image, caller, chromium, joinMs, at } = d;
  const directions = [summarize(d), summarize(d, 1, 0)];
  const phases = d.phases.map(({ link, duration, before, after }) => ({
    duration,
    link,
    drops: after.drops - before.drops,
    packets: after.packets - before.packets,
  }));
  return { profile, repeat, version, ref, image, caller, chromium, joinMs, at, phases, directions };
});
if (new Set(runs.map((r) => r.caller)).size > 1)
  throw Error("Use a fresh output directory for a new browser image.");
for (const version of ["a", "b", "c"]) {
  const images = new Set(runs.filter((r) => r.version === version).map((r) => r.image));
  if (images.size > 1)
    throw Error("Mixed " + version + " builds. Choose a fresh output directory.");
}
const rows = [];
for (const profile of new Set(runs.map((r) => r.profile))) {
  for (const version of ["a", "b", "c"]) {
    const group = runs.filter((r) => r.profile === profile && r.version === version);
    if (!group.length) continue;
    for (const [i, path] of ["Alice to Bob", "Bob to Alice"].entries()) {
      for (const phase of ["healthy", "impaired"]) {
        const stats = group.map((r) => r.directions[i][phase]).filter(Boolean);
        if (!stats.length) continue;
        const aggregate = Object.fromEntries(
          Object.keys(stats[0]).map((key) => {
            const value = median(stats.map((s) => s[key]));
            return [key, value == null ? null : Number(value.toFixed(2))];
          }),
        );
        rows.push({
          profile,
          version,
          path,
          phase,
          runs: stats.length,
          join: median(group.map((r) => r.joinMs)),
          ...aggregate,
        });
      }
    }
  }
}
const review = comparison(runs);
console.table(rows);
if (review) {
  console.table(review.checks);
  writeFileSync(join(dir, "comparison.json"), JSON.stringify(review, null, 2) + "\n");
}
if (process.argv.includes("--check") && (!review || !Object.values(review.checks).every(Boolean)))
  process.exitCode = 1;
writeFileSync(join(dir, "summary.json"), JSON.stringify(rows, null, 2) + "\n");
const template = readFileSync(join(import.meta.dirname, "report.html"), "utf8");
const payload = JSON.stringify({ runs, rows, review }).replaceAll("<", "\\u003c");
writeFileSync(
  join(dir, "index.html"),
  template.replace("<!--DATA-->", () => payload),
);
