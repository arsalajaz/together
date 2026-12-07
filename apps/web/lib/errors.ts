import { AppError, defaultErrorMessage, type ErrorCode } from "@together/shared";

export function errorMessage(error: unknown): string {
  if (error instanceof AppError) return error.message;
  if (error instanceof DOMException) {
    if (error.name === "NotAllowedError") return "Permission was denied or the picker was closed.";
    if (error.name === "NotFoundError") return "No capture source was found.";
    if (error.name === "NotReadableError") return "The selected source could not be captured.";
  }
  if (error instanceof Error) return error.message;
  return "Something went wrong.";
}

export function errorCode(error: unknown): ErrorCode | null {
  return error instanceof AppError ? error.code : null;
}

export { defaultErrorMessage };

/** Why a microphone or camera could not be used, for a sentence after "Joined without …". */
export function deviceErrorMessage(error: unknown): string {
  if (error instanceof DOMException) {
    if (error.name === "NotAllowedError")
      return "Permission was denied. Allow it from the address bar and try again.";
    if (error.name === "NotFoundError") return "No device was found.";
    if (error.name === "NotReadableError") return "It may be in use by another app.";
    if (error.name === "OverconstrainedError") return "The selected device is not available.";
  }
  return errorMessage(error);
}
