import {
  BUILTIN_LENSES,
  type BuiltinLensId,
  REVIEW_MAX_LENSES,
  REVIEW_MAX_MODELS,
  type ReviewLens,
  type ReviewMode,
  type ReviewModel,
  type ReviewTarget,
} from "../../../../shared/review";
import type { ReviewOverview } from "../../../../shared/review-run";
import { type CustomLens, loadCustomLenses, saveCustomLenses, upsertCustomLens } from "./lenses";
import { parsePaths, parseRange, type ReviewChoice, type StartIssue } from "./setup";

/** What the user sets up before a review: the target, the lenses, the mode and the models. */
export class ReviewForm {
  choice = $state<ReviewChoice>("uncommitted");
  session = $state<{ id: string; title: string; files: number } | null>(null);
  /** The suggested area behind the typed paths, until the user edits them. */
  area = $state<{ title: string; files: number } | null>(null);
  rangeText = $state("");
  pathsText = $state("");
  selectedLenses = $state<BuiltinLensId[]>(["correctness", "security"]);
  customLenses = $state<CustomLens[]>(loadCustomLenses());
  selectedCustomIds = $state<string[]>([]);
  mode = $state<ReviewMode>("single");
  models = $state<ReviewModel[]>([]);
  note = $state("");

  /** The user picked a target: a fresh overview no longer moves the choice. */
  #chosen = false;

  /** The lenses a run starts with: built-in ones in their fixed order, then the user's own. */
  get lenses(): ReviewLens[] {
    const lenses: ReviewLens[] = [];
    for (const id of BUILTIN_LENSES) {
      if (this.selectedLenses.includes(id)) lenses.push({ kind: "builtin", id });
    }
    for (const lens of this.customLenses) {
      if (this.selectedCustomIds.includes(lens.id)) lenses.push({ ...lens });
    }
    return lenses;
  }

  /** The target as the engine reads it, or null while the typed text is not usable. */
  get target(): ReviewTarget | null {
    const choice = this.choice;
    if (choice === "range") {
      const range = parseRange(this.rangeText);
      return range ? { kind: "range", ...range } : null;
    }
    if (choice === "paths") {
      const paths = parsePaths(this.pathsText);
      if (paths.length === 0) return null;
      const title = this.area?.title.slice(0, 120);
      return title ? { kind: "paths", paths, title } : { kind: "paths", paths };
    }
    if (choice === "session") {
      const session = this.session;
      if (!session) return null;
      return { kind: "session", sessionId: session.id, title: session.title.slice(0, 160) };
    }
    return { kind: choice };
  }

  /** Files of the chosen target as far as the overview knows: 0 when it cannot know. */
  files(overview: ReviewOverview | null): number {
    const choice = this.choice;
    if (choice === "project") return overview?.projectFiles ?? 0;
    if (choice === "session") return this.session?.files ?? 0;
    if (choice === "paths") return this.area?.files ?? 0;
    if (choice === "range") return 0;
    return overview?.presets.find((preset) => preset.kind === choice)?.files ?? 0;
  }

  /** Why this form cannot start a review. */
  issue(overview: ReviewOverview | null): StartIssue | null {
    const choice = this.choice;
    if (choice === "range") return parseRange(this.rangeText) ? null : "range";
    if (choice === "paths") return parsePaths(this.pathsText).length > 0 ? null : "paths";
    if (choice === "session") return this.session ? null : "session";
    if (choice === "project") return null;
    const preset = overview?.presets.find((item) => item.kind === choice);
    return preset && !preset.issue ? null : "preset";
  }

  /** Points the form at the first preset that can start, unless the user already chose. */
  settle(overview: ReviewOverview): void {
    if (this.#chosen) return;
    const ready = overview.presets.find((preset) => !preset.issue);
    this.choice = ready ? ready.kind : "project";
  }

  choose(choice: ReviewChoice): void {
    this.choice = choice;
    this.#chosen = true;
  }

  chooseSession(id: string, title: string, files: number): void {
    this.session = { id, title, files };
    this.choose("session");
  }

  /** Puts a suggested area into the paths field, where it can still be edited. */
  chooseArea(title: string, paths: readonly string[], files: number): void {
    this.pathsText = paths.join(", ");
    this.area = { title, files };
    this.choose("paths");
  }

  typePaths(text: string): void {
    this.pathsText = text;
    this.area = null;
    this.choose("paths");
  }

  typeRange(text: string): void {
    this.rangeText = text;
    this.choose("range");
  }

  toggleLens(id: BuiltinLensId): void {
    const on = this.selectedLenses.includes(id);
    if (on && this.lenses.length > 1) {
      this.selectedLenses = this.selectedLenses.filter((item) => item !== id);
    } else if (!on && this.lenses.length < REVIEW_MAX_LENSES) {
      this.selectedLenses = [...this.selectedLenses, id];
    }
  }

  toggleCustomLens(id: string): void {
    const on = this.selectedCustomIds.includes(id);
    if (on && this.lenses.length > 1) {
      this.selectedCustomIds = this.selectedCustomIds.filter((item) => item !== id);
    } else if (!on && this.lenses.length < REVIEW_MAX_LENSES) {
      this.selectedCustomIds = [...this.selectedCustomIds, id];
    }
  }

  /** Saves a lens for good and selects it. A title that exists gets the new instructions. */
  saveCustomLens(title: string, instructions: string): boolean {
    const next = upsertCustomLens(this.customLenses, title, instructions);
    if (!next) return false;
    this.customLenses = next.lenses;
    saveCustomLenses(next.lenses);
    if (!this.selectedCustomIds.includes(next.id) && this.lenses.length < REVIEW_MAX_LENSES) {
      this.selectedCustomIds = [...this.selectedCustomIds, next.id];
    }
    return true;
  }

  removeCustomLens(id: string): void {
    this.customLenses = this.customLenses.filter((lens) => lens.id !== id);
    this.selectedCustomIds = this.selectedCustomIds.filter((item) => item !== id);
    saveCustomLenses(this.customLenses);
    if (this.lenses.length === 0) this.selectedLenses = ["correctness"];
  }

  addModel(provider: string, model: string): void {
    if (this.models.length >= REVIEW_MAX_MODELS || this.#hasModel(provider, model)) return;
    this.models = [...this.models, { provider, model }];
  }

  setModel(index: number, provider: string, model: string): void {
    if (this.#hasModel(provider, model)) return;
    this.models = this.models.map((item, at) => (at === index ? { provider, model } : item));
  }

  removeModel(index: number): void {
    this.models = this.models.filter((_, at) => at !== index);
  }

  #hasModel(provider: string, model: string): boolean {
    return this.models.some((item) => item.provider === provider && item.model === model);
  }
}
