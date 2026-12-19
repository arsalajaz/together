# Linux call lab

Reproduce a one-way webcam interruption with real UDP traffic, then compare the original, first adaptive and revised calls. Use this from the repository root with Node 22.12+, pnpm and a running local Docker Linux engine. The kernel must support `sch_netem`. The tested setup was Docker Desktop on Apple Silicon with ten virtual CPUs and 8 GB of VM memory.

## Run a comparison

```sh
pnpm benchmark:calls --profile comparison --repeats 5 --out test-results/call-lab/run1
```

Open `test-results/call-lab/run1/index.html`. Choose a network profile, a direction and a trial. Hover over the colored blocks or drag the slider to compare each second. The tables show medians across trials. Each trial also saves a JSON trace, including the image IDs, network settings, observed kernel packet counters and per-second media stats. The aggregate table is in `summary.json`.

| Build | Source                                                             |
| ----- | ------------------------------------------------------------------ |
| A     | Original calling implementation, Git commit `ba0d411`              |
| B     | First adaptive implementation, Git commit `1297a1a`                |
| C     | The local source tree at build time, including uncommitted changes |

The two historical commits must exist locally. The runner pipes Git archive snapshots to the same production Dockerfile each commit shipped. No checkout or reset is needed. It builds C from the current tree. All calls use one browser image. The first build needs internet access for dependencies, Chromium and fonts. The trials themselves run on an internal Docker bridge with no published ports. No account, TURN service, LiveKit credentials, microphone, camera or real meeting is needed.

The runner executes trials sequentially and rotates the order of the requested versions on each repetition. A comparison takes about 80 seconds per build per trial on the tested system, plus image build time. Keep the computer awake and avoid other heavy workloads during benchmarks.

## Useful commands

```sh
# Reproduce against just the first adaptive implementation
pnpm benchmark:calls --versions b --profile bursts --out test-results/call-lab/repro

# Test the other sender with images already built by the first command
pnpm benchmark:calls --versions a,b,c --profile reverse --skip-build --out test-results/call-lab/run1

# Regenerate the dashboard and return an error for failed comparison checks
pnpm benchmark:report test-results/call-lab/run1 --check

# Check the statistics calculations
node --test infrastructure/call-lab/metrics.test.mjs
```

Always use a fresh output directory when the images change. Use `--start N` to continue numbering trials. The same profile, repeat number and version refer to the same file. The report refuses to combine different images under one label. With `--skip-build`, verify the local `vibe-lab:a`, `vibe-lab:b`, `vibe-lab:c` and `vibe-lab:caller` tags still identify the intended images. The runner removes test containers and their private network on completion and leaves the images cached.

## Conditions

The controller gives each participant a separate Chromium process in its own Linux network namespace. A short-lived helper shares only that caller's namespace. It has `NET_ADMIN` and applies Linux traffic control on that namespace's `eth0`. The browser runs as the unprivileged node user. Playwright control travels over standard input and output. The runner never changes the host's routes or traffic control rules.

Each browser gets the same looping 1280×720, 30 FPS moving test pattern and synthetic speech. Each new room starts with both cameras and microphones enabled. The runner requires both clients to receive audio samples and display moving video before an eight-second warmup. It verifies UDP paths, records Linux queue counters before and after each phase, and rejects a high-loss run if the kernel recorded no drops. The controller observes `getStats()`, sender parameters and tile frame callbacks without modifying the returned statistics.

The clean link is 30 Mbps with 5 ms one-way delay on each side. Each burst limits one sender to 500 Kbps with 25 ms delay, 5 ms jitter, 25% random loss and a 15-packet queue for two seconds. Actual loss can be higher because the queue can overflow. There is no fixed packet-loss sequence. The other sender keeps its clean egress. Traffic shaping applies to all outgoing traffic, including signaling and return feedback for the opposite stream.

| Profile      | Schedule                                                                                            |
| ------------ | --------------------------------------------------------------------------------------------------- |
| `comparison` | 20 seconds clean, three two-second bursts separated by eight clean seconds, then 26 seconds clean   |
| `reverse`    | Identical schedule with Bob's egress impaired instead of Alice's                                    |
| `bursts`     | Three bursts immediately after warmup, with eight seconds between bursts and 20 seconds of recovery |
| `healthy`    | 30 clean seconds                                                                                    |
| `weak`       | 30 seconds at 250 Kbps with 3% loss, then 25 seconds clean                                          |
| `outage`     | Five seconds of complete one-way packet loss, then 25 seconds clean                                 |
| `dynamic`    | Clean, 500 Kbps, extra loss, 150 Kbps, outage, limited recovery and 75 seconds clean                |
| `upload1000` | 15 seconds clean, 90 seconds at 1,000 Kbps with 20 ms delay and a 30-packet queue, 20 seconds clean |
| `upload600`  | The same schedule at 600 Kbps with a 20-packet queue                                                |
| `upload300`  | The same schedule at 300 Kbps with 30 ms delay and a 12-packet queue                                |
| `upload90`   | The same schedule at 90 Kbps with 40 ms delay and an 8-packet queue                                 |
| `random3`    | The same schedule with 3% random loss and 20 ms delay on an otherwise clean link                    |
| `random6`    | The same schedule with 6% random loss                                                               |

Pass a comma-separated list or `--profile all` to run several schedules. The default is `comparison`. The six marginal-link profiles show whether the camera ceiling settles on a sustained narrow or lossy link, or keeps oscillating. Each takes about 2.5 minutes per build.

## Reading the results

- **Video availability** measures the fraction of one-second intervals with a new video frame at the remote tile. One frame is enough. Check both FPS and resolution to judge how smooth and clear the result was.
- **Longest gap** counts consecutive intervals without a new frame. **Disabled** records the sender's encoding state. **Hidden** records whether the receiving tile is showing an avatar. Those values can differ at transition boundaries.
- **Audio delivery** counts intervals with inbound audio packets. **Concealment** divides the change in synthesized audio samples by the change in received audio samples. **Buffer** divides the change in jitter buffer delay by the emitted sample count. Packet delivery alone cannot prove that every word was intelligible.
- **Join** runs from the second caller opening the lobby through both callers receiving audio and at least three rendered frames. It includes the automated lobby controls. **CPU** in the JSON summary measures receiver container CPU usage as a percentage of one core.
- **Healthy** covers the interval before the first impairment. **Stress and recovery** includes clean time between and after bursts so a stuck camera counts against the build. Compare both directions. The application lifting a ceiling does not guarantee the browser has already restored the original resolution.

### Regression checks

The dashboard pools only matched sets of A, B and C with the same trial number and the same `comparison` or `reverse` profile. The summary in `comparison.json` uses both directions of the clean lead-in and the intentionally impaired direction of each stress window. It compares the revised build with the original. `--check` returns a nonzero exit code if no comparison is possible, a build is missing from any set or a check needs review.

- No missing audio or video intervals, paused encoders, hidden remote tiles or network warnings on a clean link.
- Median clean render and decode rates at least 97% of the original. Median clean picture height at least as high. Median join time at most 200 ms slower and median receiver CPU at most 5% higher.
- No encoder pause during the short bursts, no gap longer than two sampling intervals, and the full camera bitrate ceiling restored during the final clean window. Both directions must receive audio packets in every interval.

These are engineering checks. Local browser scheduling affects frame callbacks, CPU and startup time. Repeat on a quiet host and inspect variation before attributing a difference to a change in the app.

This benchmark covers two-party peer-to-peer calls. The controlled lab cannot establish device-specific hardware behavior, perceived speech quality, cellular handoffs or behavior through TURN and LiveKit. Use the [field checklist](TESTING.md#call-quality) and the separate LiveKit tests for those checks.

## Initial comparison on 18 December 2026

Five matched sets used Chromium 156.0.8078.149 on Linux ARM64. Three impaired Alice's upload and two impaired Bob's. Each call ran the 20-second clean lead-in and the same 48-second stress and recovery schedule. Clean metrics use the median across the ten receiving endpoints for each build. Stress metrics use the affected receiver in each call. Counts cover all five calls.

| Measurement                         | A · Original | B · First adaptive | C · Revised |
| ----------------------------------- | -----------: | -----------------: | ----------: |
| Healthy rendered FPS                |        27.32 |              26.82 |       26.61 |
| Healthy decoded FPS                 |        29.94 |              29.94 |       29.94 |
| Healthy received height             |         540p |               540p |        540p |
| Healthy received video rate         |   1,494 Kbps |         1,494 Kbps |  1,494 Kbps |
| Healthy receiver CPU, % of one core |         50.4 |               48.0 |        64.6 |
| Join time                           |       882 ms |             860 ms |      935 ms |
| Stress intervals with a new frame   |      240/240 |             76/240 |     240/240 |
| Longest gap without a frame         |  0 intervals |       33 intervals | 0 intervals |
| Stress rendered FPS                 |        23.54 |               2.92 |       11.21 |
| Stress intervals with audio packets |      240/240 |            240/240 |     240/240 |
| Stress audio concealment            |        2.83% |              3.46% |       3.43% |
| Stress audio buffer delay           |       223 ms |             131 ms |       78 ms |

With the first adaptive build, just six seconds of configured impairment in each call repeatedly disabled the sender. With the revised build, the camera encoder stayed enabled and its full 1.5 Mbps ceiling returned 19–23 seconds after the last burst. The original left the ceiling in place throughout. The original produced the smoothest video under stress. The revised build had the shortest measured audio buffer delay. Neither metric alone measures perceived call quality.

The healthy CPU check failed. The revised median was 28.2% above the original, beyond the proposed 5% margin. The measurements include Chromium, software media processing and the measurement process in each container. This experiment does not identify which component accounts for the difference. The clean frame rate, height, join time, audio delivery and camera availability checks passed.

A separate 30-second clean-only control ran B, C and A in that order, with no impairments. Mean receiver CPU across the two endpoints was 53.4% of a core for A, 66.9% for B and 63.6% for C. Both endpoints received fresh frames and audio packets in every interval for every build. CPU use remained higher than the original and the ranking of B and C changed. Treat the extra CPU cost as unresolved.

The recorded app image ID prefixes were `f46673779c70`, `23e36977a2e4` and `d3be7430568b`, respectively. The initial experiment reused the original and first adaptive runs during tuning. Later runs rotated the build order. Raw loss sequences, host load and scheduling vary between calls.
