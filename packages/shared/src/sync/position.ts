import type { PlaybackState } from "../schemas/playback";

/**
 * Expected playback position (seconds) at server time `serverNow`, extrapolated from the
 * authoritative state: position + elapsed × rate while playing.
 */
export function expectedPosition(
  state: Pick<PlaybackState, "positionSeconds" | "playing" | "playbackRate" | "updatedAt">,
  serverNow: number,
): number {
  if (!state.playing) return state.positionSeconds;
  const elapsedSeconds = Math.max(0, serverNow - state.updatedAt) / 1000;
  return Math.max(0, state.positionSeconds + elapsedSeconds * state.playbackRate);
}

/** Drift in ms between a local position and the authoritative one (positive = local ahead). */
export function driftMs(localSeconds: number, expectedSeconds: number): number {
  return (localSeconds - expectedSeconds) * 1000;
}

/**
 * Returns a copy of `state` re-anchored at `serverNow` (positionSeconds advanced by elapsed
 * playback time). Used by the server before applying a change.
 */
export function rebasePlaybackState<T extends PlaybackState>(state: T, serverNow: number): T {
  return { ...state, positionSeconds: expectedPosition(state, serverNow), updatedAt: serverNow };
}
