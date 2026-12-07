import { AppError, defaultErrorMessage, type ErrorCode } from "@together/shared";

export function errorMessage(error: unknown): string {
  if (error instanceof AppError) return error.message;
  if (error instanceof DOMException) {
    if (error.name === "NotAllowedError")
      return "Your browser didn’t allow it. Check the permission next to the address bar.";
    if (error.name === "NotFoundError") return "There was nothing to share.";
    if (error.name === "NotReadableError")
      return "That couldn’t be shared. Another app may be using it.";
  }
  if (error instanceof Error) return error.message;
  return "Something went wrong. Try again in a moment.";
}

export function errorCode(error: unknown): ErrorCode | null {
  return error instanceof AppError ? error.code : null;
}

export { defaultErrorMessage };

/** Why a microphone or camera could not be used, for a sentence after "Joined without …". */
export function deviceErrorMessage(error: unknown): string {
  if (error instanceof DOMException) {
    if (error.name === "NotAllowedError")
      return "Your browser blocked it. Click the icon at the left of the address bar, choose Allow, then try again.";
    if (error.name === "NotFoundError") return "We couldn’t find one. Is it plugged in?";
    if (error.name === "NotReadableError")
      return "Another app may be using it. Close that app, then try again.";
    if (error.name === "OverconstrainedError")
      return "That device isn’t available any more. Pick another one.";
  }
  return errorMessage(error);
}
