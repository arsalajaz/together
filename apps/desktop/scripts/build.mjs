// pnpm build:desktop: the optimized app for this computer's system, without test devices.
import { binary, buildRelease, environment } from "./tools.mjs";

await buildRelease(environment());
console.info(`\nBuilt ${binary("release")}`);
