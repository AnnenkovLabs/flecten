export type SandboxErrorCode =
  | "not_a_repository"
  | "no_commits"
  | "git_failed"
  | "unknown_sandbox"
  | "has_changes"
  | "ports_exhausted"
  | "invalid_config"
  | "setup_failed";

/** A sandbox operation that could not be done. The message is written for the user. */
export class SandboxError extends Error {
  readonly code: SandboxErrorCode;

  constructor(code: SandboxErrorCode, message: string) {
    super(message);
    this.name = "SandboxError";
    this.code = code;
  }
}
