/** Cryptographically random base64url string from `byteLength` random bytes. */
export function randomBase64Url(byteLength: number): string {
  const bytes = new Uint8Array(byteLength);
  globalThis.crypto.getRandomValues(bytes);
  let binary = "";
  for (const byte of bytes) binary += String.fromCharCode(byte);
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

/** Unique identifier for a playback command (used for idempotency and origin tracking). */
export function createCommandId(): string {
  return randomBase64Url(12);
}
