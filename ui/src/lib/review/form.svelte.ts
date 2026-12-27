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
import type { ReviewOverview, ReviewSuggestions } from "../../../../shared/review-run";
import { type CustomLens, loadCustomLenses, saveCustomLenses, upsertCustomLens } from "./lenses";
import {
  areaPaths,
  changeStations,
  parseRange,
  type ReviewChoice,
  type ScopeTab,
  type StartIssue,
  tabOf,
} from "./setup";

/** A lens the agent proposed. Picking it turns it on for the coming runs without saving it. */
export interface SuggestedLens {
  title: string;
  instructions: string;
}

const BRIEF_LENGTH = 2000;

function sameTitle(left: string, right: string): boolean {
  return left.toLowerCase() === right.toLowerCase();
}

/** What the user sets up before a review: the scope and the lenses, then depth and models. */
export class ReviewForm {
  /** How the scope is being picked: recent changes, the agent's picks or the user's words. */
  tab = $state<ScopeTab>("changes");
  choice = $state<ReviewChoice>("uncommitted");
  /** A session to review. `verify` is what the agent proposed to check in it. */
  session = $state<{ id: string; title: string; files: number; verify: string } | null>(null);
  /** The suggested area behind a `paths` choice. */
  area = $state<{ title: string; paths: string[]; files: number } | null>(null);
  rangeText = $state("");
  briefText = $state("");
  selectedLenses = $state<BuiltinLensId[]>(["correctness", "security"]);
  customLenses = $state<CustomLens[]>(loadCustomLenses());
  selectedCustomIds = $state<string[]>([]);
  pickedSuggested = $state<SuggestedLens[]>([]);
  mode = $state<ReviewMode>("single");
  models = $state<ReviewModel[]>([]);

  /** The user picked a target: fresh overviews and suggestions no longer move the choice. */
  #chosen = false;
  /** The last choice on each tab, so coming back to a tab restores it. */
  #lastChoice: Partial<Record<ScopeTab, ReviewChoice>> = {};

  /** The lenses a run starts with: built-in ones in their fixed order, the user's, the agent's. */
  get lenses(): ReviewLens[] {
    const lenses: ReviewLens[] = [];
    for (const id of BUILTIN_LENSES) {
      if (this.selectedLenses.includes(id)) lenses.push({ kind: "builtin", id });
    }
    for (const lens of this.customLenses) {
      if (this.selectedCustomIds.includes(lens.id)) lenses.push({ ...lens });
    }
    for (const [index, lens] of this.pickedSuggested.entries()) {
      const id = `suggested_${index + 1}`;
      lenses.push({ kind: "custom", id, title: lens.title, instructions: lens.instructions });
    }
    return lenses;
  }

  /** What reviewers are told besides the lenses: what the agent asked to verify in a session. */
  get note(): string {
    return this.choice === "session" ? (this.session?.verify ?? "") : "";
  }

  /** The target as the engine reads it, or null while the choice is not usable. */
  get target(): ReviewTarget | null {
    const choice = this.choice;
    if (choice === "range") {
      const range = parseRange(this.rangeText);
      return range ? { kind: "range", ...range } : null;
    }
    if (choice === "brief") {
      const text = this.briefText.trim().slice(0, BRIEF_LENGTH);
      return text ? { kind: "brief", text } : null;
    }
    if (choice === "paths") {
      const area = this.area;
      const paths = areaPaths(area?.paths ?? []);
      if (!area || paths.length === 0) return null;
      return { kind: "paths", paths, title: area.title.slice(0, 120) };
    }
    if (choice === "session") {
      const session = this.session;
      if (!session) return null;
      return { kind: "session", sessionId: session.id, title: session.title.slice(0, 160) };
    }
    return { kind: choice };
  }

  /** A range or a described scope is counted by the engine, after the run starts. */
  get filesUnknown(): boolean {
    return this.choice === "range" || this.choice === "brief";
  }

  /** Files of the chosen target as far as the overview knows: 0 when it cannot know. */
  files(overview: ReviewOverview | null): number {
    const choice = this.choice;
    if (choice === "project") return overview?.projectFiles ?? 0;
    if (choice === "session") return this.session?.files ?? 0;
    if (choice === "paths") return this.area?.files ?? 0;
    if (this.filesUnknown) return 0;
    return overview?.presets.find((preset) => preset.kind === choice)?.files ?? 0;
  }

  /** Why this form cannot start a review. */
  issue(overview: ReviewOverview | null): StartIssue | null {
    const choice = this.choice;
    if (choice === "range") return parseRange(this.rangeText) ? null : "range";
    if (choice === "brief") return this.briefText.trim() ? null : "brief";
    if (choice === "paths") return this.target ? null : "scope";
    if (choice === "session") return this.session ? null : "session";
    if (choice === "project") return null;
    const preset = overview?.presets.find((item) => item.kind === choice);
    return preset && !preset.issue ? null : "preset";
  }

  /** Points the form at the newest change that can start, unless the user already chose. */
  settle(overview: ReviewOverview): void {
    if (this.#chosen) return;
    const ready = changeStations(overview.presets).at(-1);
    if (ready) {
      this.tab = "changes";
      this.choice = ready.kind;
      return;
    }
    this.tab = "picks";
    this.choice = this.area ? "paths" : "project";
  }

  /** An untouched picks tab moves from the whole project to the agent's first area. */
  settleSuggestions(suggestions: ReviewSuggestions): void {
    const area = suggestions.areas[0];
    if (this.#chosen || this.tab !== "picks" || this.choice !== "project" || !area) return;
    this.area = { title: area.title, paths: [...area.paths], files: area.files };
    this.choice = "paths";
  }

  /** Opens a tab on its last choice, or on the first sensible one there. */
  openTab(
    tab: ScopeTab,
    overview: ReviewOverview | null,
    suggestions: ReviewSuggestions | null,
  ): void {
    const last = this.#lastChoice[tab];
    if (last) {
      this.choose(last);
      return;
    }
    if (tab === "brief") {
      this.choose("brief");
      return;
    }
    if (tab === "changes") {
      this.choose(changeStations(overview?.presets ?? []).at(-1)?.kind ?? "range");
      return;
    }
    const area = suggestions?.areas[0];
    if (area) this.chooseArea(area.title, area.paths, area.files);
    else this.choose("project");
  }

  choose(choice: ReviewChoice): void {
    this.choice = choice;
    this.tab = tabOf(choice);
    this.#lastChoice[this.tab] = choice;
    this.#chosen = true;
  }

  chooseSession(id: string, title: string, files: number, verify = ""): void {
    this.session = { id, title, files, verify };
    this.choose("session");
  }

  chooseArea(title: string, paths: readonly string[], files: number): void {
    this.area = { title, paths: [...paths], files };
    this.choose("paths");
  }

  typeRange(text: string): void {
    this.rangeText = text;
    this.choose("range");
  }

  typeBrief(text: string): void {
    this.briefText = text;
    this.choose("brief");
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

  isSuggestedPicked(title: string): boolean {
    return this.pickedSuggested.some((lens) => sameTitle(lens.title, title));
  }

  /** Turns a suggested lens on or off for the coming runs. Nothing is saved. */
  toggleSuggested(lens: SuggestedLens): void {
    const on = this.isSuggestedPicked(lens.title);
    if (on && this.lenses.length > 1) {
      this.pickedSuggested = this.#withoutSuggested(lens.title);
    } else if (!on && this.lenses.length < REVIEW_MAX_LENSES) {
      const picked = { title: lens.title, instructions: lens.instructions };
      this.pickedSuggested = [...this.pickedSuggested, picked];
    }
  }

  /** Keeps a suggested lens for good: it becomes one of the user's own lenses and stays on. */
  pinSuggested(lens: SuggestedLens): boolean {
    this.pickedSuggested = this.#withoutSuggested(lens.title);
    return this.saveCustomLens(lens.title, lens.instructions);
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

  #withoutSuggested(title: string): SuggestedLens[] {
    return this.pickedSuggested.filter((item) => !sameTitle(item.title, title));
  }

  #hasModel(provider: string, model: string): boolean {
    return this.models.some((item) => item.provider === provider && item.model === model);
  }
}
