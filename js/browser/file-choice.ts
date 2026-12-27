import { randomUUID } from "node:crypto";
import type { FileChooser, Page } from "playwright-core";
import {
  type BrowserCommand,
  type BrowserState,
  FILE_CHOICE_MAX_BYTES,
} from "../../shared/browser";

/**
 * A file field the person clicked: what they choose in their own window goes into it. The files
 * stay in memory, so the model gets no path and nothing is left to delete.
 */

const SET_MS = 30_000;

type Choice = Extract<BrowserCommand, { action: "files" }>;

export class FileChoice {
  shown: BrowserState["chooser"];
  #field: FileChooser | undefined;
  #files: { name: string; mimeType: string; parts: Buffer[] }[] = [];
  #bytes = 0;
  readonly #heard = new Set<Page>();

  constructor(private readonly changed: () => void) {}

  /** Listens to these pages and no others; a choice of another page is over. */
  follow(pages: Page[]): void {
    for (const page of this.#heard)
      if (!pages.includes(page)) {
        this.#heard.delete(page);
        page.off("filechooser", this.#offered);
      }
    for (const page of pages)
      if (!this.#heard.has(page)) {
        this.#heard.add(page);
        page.on("filechooser", this.#offered);
      }
    if (this.#field && !this.#heard.has(this.#field.page())) this.#clear();
  }

  /** The choice is over; with a page, only one that the page asked for. */
  end(page?: Page): void {
    if (!this.#field || (page && this.#field.page() !== page)) return;
    this.#clear();
    this.changed();
  }

  /** Takes the next piece, or ends the choice. One that is over takes nothing. */
  async receive({ id, piece, end }: Choice): Promise<void> {
    const field = this.#field;
    if (!field || this.shown?.id !== id) return;
    if (piece) this.#add(piece);
    if (!end) return;
    const files = this.#files.map(({ parts, ...file }) => ({
      ...file,
      buffer: Buffer.concat(parts),
    }));
    this.end();
    if (end === "send") await field.setFiles(files, { timeout: SET_MS });
  }

  #add({ file, name, mimeType, data }: NonNullable<Choice["piece"]>): void {
    const bytes = Buffer.from(data, "base64");
    this.#bytes += bytes.length;
    if (this.#bytes >= FILE_CHOICE_MAX_BYTES) {
      this.end();
      throw new Error("The chosen files are larger than 50 MB.");
    }
    if (file === this.#files.length) this.#files.push({ name, mimeType, parts: [] });
    const target = this.#files[file];
    if (!target) throw new Error("A piece of a file came out of order.");
    target.parts.push(bytes);
  }

  #clear(): void {
    this.#field = undefined;
    this.shown = undefined;
    this.#files = [];
    this.#bytes = 0;
  }

  readonly #offered = async (field: FileChooser): Promise<void> => {
    const accept = await field
      .element()
      .getAttribute("accept")
      .catch(() => null);
    // Control may have gone back meanwhile.
    if (!this.#heard.has(field.page())) return;
    this.#clear();
    this.#field = field;
    this.shown = {
      id: randomUUID(),
      multiple: field.isMultiple(),
      ...(accept ? { accept: accept.slice(0, 1_000) } : {}),
    };
    this.changed();
  };
}
