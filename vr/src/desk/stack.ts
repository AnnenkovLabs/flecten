import { t } from "../text";
import type { Choice, List, Pager, Row, View } from "./list";
import { paginate } from "./paging";

const PER_PAGE = 6;

/** What one page puts on the board, read anew at every redraw. */
export interface Body {
  text?: string | undefined;
  path?: string;
  /** Rows that stay on top of every page of `rows`. */
  pinned?: Row[];
  rows?: Row[];
  /** Loads the next rows, when the source has more than it gave. */
  fetch?: (() => Promise<void>) | undefined;
  choices?: Choice[];
  reading?: View["reading"];
  pager?: Pager;
}

export interface Page {
  title(): string;
  /** Runs when the page opens; may hand over to another page. */
  load?(): Promise<Page | undefined>;
  body(): Body;
}

export interface StackHost {
  /** Why a request failed, in one plain sentence. */
  reason(error: unknown): string;
  keyboard: {
    ask(title: string, initial: string, done: (text: string | undefined) => void): void;
    close(): void;
  };
}

interface Entry {
  page: Page;
  at: number;
}

/** The pages of the menu board on top of each other, with loading and failures shown on it. */
export function createStack(list: List, host: StackHost) {
  let entries: Entry[] = [];
  /** A request on its way, or the one that failed. */
  let wait: { quiet?: boolean; failed?: string; retry?(): void } | undefined;
  let asking = false;
  /** Grows with every move, so a late answer does not move the person back. */
  let moved = 0;

  function render(): void {
    const top = entries.at(-1);
    if (!top || asking || (wait?.quiet && !wait.failed)) return;
    const back = entries.length > 1 ? () => go(entries.slice(0, -1)) : undefined;
    const base = { id: top, title: top.page.title(), back, close };
    if (wait) {
      const { retry } = wait;
      list.show({
        ...base,
        text: wait.failed ?? t("Loading…"),
        choices: retry ? [{ label: t("Try again"), tone: "amber", press: retry }] : undefined,
      });
      return;
    }
    const { pinned = [], rows, fetch, ...body } = top.page.body();
    if (!rows) {
      list.show({ ...base, ...body, rows: pinned });
      return;
    }
    const slice = () =>
      paginate(rows.length, PER_PAGE - pinned.length, top.at, fetch !== undefined);
    const part = slice();
    top.at = part.page;
    const turn = (by: number) => () => {
      top.at += by;
      if (slice().fetch && fetch) act(fetch, render);
      else render();
    };
    list.show({
      ...base,
      ...body,
      rows: [...pinned, ...rows.slice(part.start, part.end)],
      pager: part.single
        ? undefined
        : {
            label: part.label,
            previous: part.previous ? turn(-1) : undefined,
            next: part.next ? turn(1) : undefined,
          },
    });
  }

  /** Calls the agent: "Loading…" meanwhile, and the reason with "Try again" when it fails. */
  function act(job: () => Promise<unknown>, then: () => void, quiet = false): void {
    if (wait && !wait.failed) return;
    const mine = ++moved;
    wait = { quiet };
    render();
    job().then(
      () => {
        if (mine !== moved) return;
        wait = undefined;
        then();
      },
      (error: unknown) => {
        if (mine !== moved) return;
        wait = { failed: host.reason(error), retry: () => act(job, then) };
        render();
      },
    );
  }

  function go(next: Entry[]): void {
    moved++;
    wait = undefined;
    entries = next;
    render();
  }

  function load(entry: Entry): void {
    const fetch = entry.page.load;
    if (!fetch) {
      render();
      return;
    }
    let instead: Page | undefined;
    act(
      async () => {
        instead = await fetch();
      },
      () => {
        if (!instead) return render();
        entry.page = instead;
        load(entry);
      },
    );
  }

  function close(): void {
    const question = asking;
    moved++;
    asking = false;
    wait = undefined;
    entries = [];
    list.hide();
    if (question) host.keyboard.close();
  }

  return {
    get page(): Page | undefined {
      return entries.at(-1)?.page;
    },
    render,
    act,
    close,
    /** No board unless the request fails; then the reason stands on one under this title. */
    quietly(title: string, job: () => Promise<unknown>, then: () => void): void {
      close();
      entries = [{ page: { title: () => title, body: () => ({}) }, at: 0 }];
      act(job, then, true);
    },
    /** Loads the open page again, from its first rows. */
    reload(): void {
      const top = entries.at(-1);
      if (!top) return;
      top.at = 0;
      load(top);
    },
    /** A new first page. */
    open(page: Page): void {
      close();
      const entry = { page, at: 0 };
      entries = [entry];
      load(entry);
    },
    push(page: Page): void {
      const entry = { page, at: 0 };
      moved++;
      wait = undefined;
      entries.push(entry);
      load(entry);
    },
    back: (): void => go(entries.slice(0, -1)),
    /** A choice was made: the first page shows the new state. */
    home: (): void => go(entries.slice(0, 1)),
    /** The keyboard takes the place of the board until the answer. */
    ask(title: string, initial: string, done: (text: string) => void): void {
      const mine = ++moved;
      asking = true;
      list.hide();
      host.keyboard.ask(title, initial, (text) => {
        if (mine !== moved) return;
        asking = false;
        if (text === undefined) render();
        else done(text);
      });
    },
  };
}

export type Stack = ReturnType<typeof createStack>;
