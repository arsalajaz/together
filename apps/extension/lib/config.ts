/** Build-time configuration (public values only). */
export const WEB_URL = (import.meta.env.WXT_PUBLIC_WEB_URL || "http://localhost:3000").replace(
  /\/+$/,
  "",
);
export const WEB_ORIGIN = new URL(WEB_URL).origin;
export const SOCKET_URL = import.meta.env.WXT_PUBLIC_SOCKET_URL || "http://localhost:4000";

export function roomUrl(roomId: string): string {
  return `${WEB_URL}/room/${roomId}`;
}
