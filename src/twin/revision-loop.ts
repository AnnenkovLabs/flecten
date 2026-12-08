import { detectRepetitionLoop, formatRepetitionLoop } from "../core/loop/repetition";

export const DEFAULT_MAX_REVISIONS_PER_RUN = 3;

export interface RevisionCheckInput {
  readonly phase: "prepare" | "checkpoint" | "final" | "question";
  readonly voice: string;
  readonly instructions: string;
  readonly resultText?: string | undefined;
  readonly lastEvidence?: string | undefined;
}

export interface RevisionLoopHit {
  readonly kind: "repeated_directive" | "stalled_output" | "text_repetition" | "max_revisions";
  readonly reason: string;
}

function isWhitespace(code: number): boolean {
  return (
    code === 32 ||
    code === 9 ||
    code === 10 ||
    code === 13 ||
    code === 160 ||
    code === 0x2028 ||
    code === 0x2029
  );
}

function isWordChar(ch: string, code: number): boolean {
  if ((code >= 48 && code <= 57) || (code >= 65 && code <= 90) || (code >= 97 && code <= 122)) {
    return true;
  }
  if (ch.toLowerCase() !== ch.toUpperCase()) return true;
  return (
    (code >= 0x0590 && code <= 0x06ff) ||
    (code >= 0x0900 && code <= 0x0e7f) ||
    (code >= 0x3040 && code <= 0x30ff) ||
    (code >= 0x3400 && code <= 0x9fff) ||
    (code >= 0xac00 && code <= 0xd7af)
  );
}

/** Deterministic normalization for exact-loop comparison (case and punctuation invariant, no regexes). */
function normalizeText(value: string): string {
  const parts: string[] = [];
  let start = -1;
  for (let i = 0; i < value.length; i += 1) {
    const ch = value[i] ?? "";
    const code = value.charCodeAt(i);
    if (!isWhitespace(code) && isWordChar(ch, code)) {
      if (start === -1) start = i;
    } else if (start !== -1) {
      parts.push(value.slice(start, i).toLowerCase());
      start = -1;
    }
  }
  if (start !== -1) parts.push(value.slice(start).toLowerCase());
  return parts.join(" ");
}

/**
 * Detects behavioral revision doom loops in Twin and enforces a finite per-run safety cap:
 * 1. Degenerate repetition inside Twin's own voice or instructions.
 * 2. Twin issuing the exact same revision directive twice within the same review phase.
 * 3. Agent returning identical final output and evidence after Twin already requested a revision.
 * 4. Total automatic revisions exceeding the per-run cap (prevents paraphrased loops burning budget).
 */
export class TwinRevisionLoopGuard {
  readonly #directivesByPhase = new Map<RevisionCheckInput["phase"], Set<string>>();
  readonly #finalWork = new Set<string>();
  readonly #maxRevisions: number;
  #revisions = 0;

  constructor(maxRevisions = DEFAULT_MAX_REVISIONS_PER_RUN) {
    this.#maxRevisions = maxRevisions;
  }

  reset(): void {
    this.#directivesByPhase.clear();
    this.#finalWork.clear();
    this.#revisions = 0;
  }

  observe(input: RevisionCheckInput): RevisionLoopHit | undefined {
    const voiceLoop = detectRepetitionLoop(input.voice);
    if (voiceLoop) {
      return {
        kind: "text_repetition",
        reason: formatRepetitionLoop(voiceLoop, "output"),
      };
    }
    const instructionsLoop = detectRepetitionLoop(input.instructions);
    if (instructionsLoop) {
      return {
        kind: "text_repetition",
        reason: formatRepetitionLoop(instructionsLoop, "output"),
      };
    }

    if (this.#revisions >= this.#maxRevisions) {
      return {
        kind: "max_revisions",
        reason: `Twin reached the maximum of ${this.#maxRevisions} automatic revisions for this run.`,
      };
    }

    const directiveSource = input.instructions.trim() || input.voice.trim();
    const directiveKey = normalizeText(directiveSource);
    if (directiveKey.length > 0) {
      let seen = this.#directivesByPhase.get(input.phase);
      if (!seen) {
        seen = new Set<string>();
        this.#directivesByPhase.set(input.phase, seen);
      }
      if (seen.has(directiveKey)) {
        return {
          kind: "repeated_directive",
          reason:
            "Twin repeated the same revision request. Stopped automatic revisions to prevent a loop.",
        };
      }
      seen.add(directiveKey);
    }

    if (input.phase === "final") {
      const workKey = normalizeText(`${input.resultText ?? ""}\n${input.lastEvidence ?? ""}`);
      if (workKey.length > 0) {
        if (this.#finalWork.has(workKey)) {
          return {
            kind: "stalled_output",
            reason:
              "Agent output did not change after the previous revision. Stopped automatic revisions to prevent a loop.",
          };
        }
        this.#finalWork.add(workKey);
      }
    }

    this.#revisions += 1;
    return undefined;
  }
}
