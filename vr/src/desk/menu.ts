import type { Group } from "three";
import type { VrAgent } from "../client/types";
import type { RoundResult, Touch } from "../contracts";
import { t } from "../text";
import { createList } from "./list";
import { type Chats, createChatPages } from "./menu-chats";
import { modelPage, type Squats, settingsPage } from "./menu-setup";
import { createStack, type Page, type StackHost } from "./stack";

export type MenuKind = "project" | "chat" | "model" | "settings" | "exercise";

interface MenuHost extends Chats {
  keyboard: StackHost["keyboard"];
  play(kind: RoundResult["kind"]): void;
  squats: Squats;
  connected(): boolean;
  /** A card waits or a round runs: the middle of the table is taken. */
  taken(): boolean;
  /** A menu was asked for while a card waits. */
  refused(): void;
  /** What the teammate shows leaves the table before the board comes. */
  clearTable(): void;
}

export interface Menu {
  object: Group;
  readonly shown: boolean;
  open(kind: MenuKind): void;
  newChat(): void;
  /** Something about the chat changed: redraw, and ask about a folder that needs trust. */
  setup(): void;
  close(): void;
  update(dt: number): void;
}

/** Every page of the menu board and when it opens. */
export function createMenu(touch: Touch, agent: VrAgent, host: MenuHost): Menu {
  const list = createList(touch);
  const stack = createStack(list, {
    keyboard: host.keyboard,
    // Offline, the agent's own words name its plumbing; the person needs the plain fact.
    reason: (error) =>
      (host.connected() && error instanceof Error && error.message) ||
      t("Could not connect to your computer."),
  });
  const chats = createChatPages(agent, stack, host);
  /** The folder already asked about, so that closing the question is respected. */
  let asked: string | undefined;

  function project(): Page {
    let projects: Awaited<ReturnType<VrAgent["projects"]>> = [];
    return {
      title: () => t("Project"),
      async load() {
        projects = await agent.projects();
        return undefined;
      },
      body: () => ({
        rows: projects.map((one) => {
          const current = one.path === agent.current().project?.path;
          return {
            label: one.name || t("Without a project"),
            current,
            press() {
              if (current) return stack.close();
              stack.act(
                async () => {
                  await agent.open(one.path);
                  host.changed();
                },
                () => {
                  stack.close();
                  asked = undefined;
                  checkTrust();
                },
              );
            },
          };
        }),
      }),
    };
  }

  const answer = (accept: boolean) => stack.act(() => agent.trust(accept), stack.close);
  const trust: Page = {
    title: () => t("Do you trust this folder?"),
    body: () => ({
      path: agent.setup()?.trust ?? "",
      text: t(
        "Trust enables project skills, modules, MCP servers and hooks. These can run code with your account permissions. Only trust folders you recognize.",
      ),
      choices: [
        { label: t("Trust folder"), tone: "amber", press: () => answer(true) },
        { label: t("Do not trust"), tone: "plum", press: () => answer(false) },
      ],
    }),
  };

  const exercise: Page = {
    title: () => t("Exercise"),
    body() {
      const round = (kind: RoundResult["kind"]) => () => {
        stack.close();
        host.play(kind);
      };
      return {
        rows: [
          { label: t("Cut cubes to music, 1 minute"), press: round("blades") },
          { label: t("Fruit. Sweep through several at once"), press: round("toss") },
          { label: t("Squats, 10 times"), press: round("squats") },
        ],
      };
    },
  };

  const PAGES: Record<MenuKind, () => Page> = {
    project,
    chat: chats.open,
    model: () => modelPage(agent, stack),
    settings: () => settingsPage(agent, stack, host.squats),
    exercise: () => exercise,
  };

  function show(page: Page): void {
    host.clearTable();
    stack.open(page);
  }

  function checkTrust(): void {
    const folder = agent.setup()?.trust;
    if (!folder) {
      asked = undefined;
      if (stack.page === trust) stack.close();
      return;
    }
    if (folder === asked || host.taken()) return;
    asked = folder;
    show(trust);
  }

  return {
    object: list.object,
    get shown() {
      return list.shown;
    },
    open(kind) {
      if (host.taken()) return host.refused();
      show(PAGES[kind]());
    },
    newChat() {
      stack.quietly(
        t("New chat"),
        async () => {
          await agent.openChat(undefined);
          host.changed();
        },
        stack.close,
      );
    },
    setup() {
      checkTrust();
      stack.render();
    },
    close: stack.close,
    update: list.update,
  };
}
