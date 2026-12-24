import type { ChatRow, Said, VrAgent } from "../client/types";
import { t } from "../text";
import { plain } from "./plain";
import type { Page, Stack } from "./stack";

export interface Chats {
  title(): string;
  /** The title of a chat, as it is known now. */
  named(id: string, title: string): void;
  /** Another chat was opened. */
  changed(): void;
}

/** The open chat, all chats, reading, renaming and deleting. */
export function createChatPages(agent: VrAgent, stack: Stack, chats: Chats) {
  /** Runs what opens another chat, then puts the board away. */
  const switchTo = (job: () => Promise<void>) =>
    stack.act(
      async () => {
        await job();
        chats.changed();
      },
      () => stack.close(),
    );

  function all(): Page {
    let query = "";
    let found: ChatRow[] = [];
    let more = false;
    async function fetch(from = found.length): Promise<void> {
      const next = await agent.findChats(query, from);
      found = from ? [...found, ...next.chats] : next.chats;
      more = next.more;
    }
    return {
      title: () => query || t("All chats"),
      load: async () => {
        await fetch(0);
        return undefined;
      },
      body() {
        const search = () =>
          stack.ask(t("Search"), "", (words) => {
            query = words;
            stack.reload();
          });
        const showAll = () => {
          query = "";
          stack.reload();
        };
        return {
          text: found.length ? undefined : t("Nothing found."),
          pinned: [
            query
              ? { label: t("Show all"), press: showAll }
              : { label: t("Search"), press: search },
          ],
          rows: found.map((chat) => {
            const current = chat.id === agent.current().chat;
            return {
              label: chat.title || t("New chat"),
              current,
              running: chat.running,
              press() {
                if (current) return stack.close();
                chats.named(chat.id, chat.title);
                switchTo(() => agent.openChat(chat.id));
              },
            };
          }),
          fetch: more ? () => fetch() : undefined,
        };
      },
    };
  }

  /** One message a page, from the newest one back. */
  function reading(said: readonly Said[]): Page {
    let at = said.length - 1;
    const turn = (to: number) => () => {
      at = to;
      stack.render();
    };
    return {
      title: () => (said[at]?.who === "person" ? t("You") : "Flecten"),
      body: () => ({
        reading: plain(said[at]?.text ?? ""),
        pager: {
          label: `${at + 1} / ${said.length}`,
          previous: at > 0 ? turn(at - 1) : undefined,
          next: at < said.length - 1 ? turn(at + 1) : undefined,
        },
      }),
    };
  }

  const remove: Page = {
    title: () => t("Delete this chat?"),
    body: () => ({
      text: t("It goes to the trash on your computer."),
      choices: [
        { label: t("Delete"), tone: "coral", press: () => switchTo(() => agent.deleteChat()) },
        { label: t("Keep"), tone: "plum", press: stack.back },
      ],
    }),
  };

  function open(): Page {
    let said: readonly Said[] = [];
    const rename = () =>
      stack.ask(t("Rename"), chats.title(), (title) => {
        const id = agent.current().chat;
        stack.act(
          () => agent.rename(title),
          () => {
            chats.named(id, title);
            stack.home();
          },
        );
      });
    return {
      title: () => t("Chat"),
      async load() {
        said = await agent.conversation();
        // A new, still empty chat has nothing to act on.
        return said.length ? undefined : all();
      },
      body: () => ({
        text: chats.title(),
        rows: [
          { label: t("Read the conversation"), press: () => stack.push(reading(said)) },
          { label: t("Rename"), press: rename },
          { label: t("Make a copy"), press: () => switchTo(() => agent.copyChat()) },
          { label: t("Delete"), press: () => stack.push(remove) },
          { label: t("All chats"), press: () => stack.push(all()) },
        ],
      }),
    };
  }

  return { open };
}
