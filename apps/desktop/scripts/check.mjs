// pnpm check:desktop: formatting, lints and tests, with exactly the dependencies of Cargo.lock.
// The tests start apps/server themselves, so `pnpm install` must have run.
import { environment, run } from "./tools.mjs";

const env = environment();
const all = ["--locked", "--workspace", "--all-targets", "--features", "vibe-desktop/synthetic"];
await run("cargo", ["fmt", "--all", "--check"], { env });
await run("cargo", ["clippy", ...all, "--", "-D", "warnings"], { env });
// What is packaged has no test devices, which could hide a mistake.
await run("cargo", ["clippy", "--locked", "-p", "vibe-desktop", "--", "-D", "warnings"], { env });
// A few at a time: they encode and decode video, and wait for each other.
await run("cargo", ["test", ...all, "--", "--test-threads", "3"], { env });
