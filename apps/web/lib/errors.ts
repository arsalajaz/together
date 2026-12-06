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
