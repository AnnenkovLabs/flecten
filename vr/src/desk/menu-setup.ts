import { type AccessMode, AccessModeSchema } from "../../../shared/access-mode";
import { DIFFICULTIES, DIFFICULTY_NAMES } from "../../../shared/difficulty";
import type { ModelGroup, VrAgent } from "../client/types";
import { t } from "../text";
import { accessHint, accessName, difficultyHint, levelName } from "./names";
import type { Body, Page, Stack } from "./stack";

const loading = (): Body => ({ text: t("Loading…") });

/** The model of the open chat: how hard it thinks, then which one it is. */
export function modelPage(agent: VrAgent, stack: Stack): Page {
  const models = (group: ModelGroup) =>
    group.models.map((model) => {
      const setup = agent.setup();
      return {
        label: model.name,
        current: setup?.provider === group.provider && setup.model === model.id,
        press: () => stack.act(() => agent.setModel(group.provider, model.id), stack.home),
      };
    });
  const levels: Page = {
    title: () => t("Thinking"),
    body() {
      const setup = agent.setup();
      if (!setup) return loading();
      return {
        rows: setup.levels.map((level) => ({
          label: levelName(level),
          current: level === setup.level,
          press: () => stack.act(() => agent.setLevel(level), stack.home),
        })),
      };
    },
  };
  return {
    title: () => t("Model"),
    body() {
      const setup = agent.setup();
      if (!setup) return loading();
      const groups = agent.models();
      const [only] = groups;
      return {
        text:
          setup.level === "auto"
            ? setup.modelName
            : `${setup.modelName} · ${levelName(setup.level)}`,
        pinned: setup.levels.length
          ? [
              {
                label: t("Thinking"),
                value: levelName(setup.level),
                press: () => stack.push(levels),
              },
            ]
          : [],
        rows:
          groups.length === 1 && only
            ? models(only)
            : groups.map((group) => ({
                label: group.name,
                value: String(group.models.length),
                current: group.provider === setup.provider,
                press: () =>
                  stack.push({ title: () => group.name, body: () => ({ rows: models(group) }) }),
              })),
      };
    },
  };
}

export interface Squats {
  get(): boolean;
  set(on: boolean): void;
}

/** How the chat works: the mode, the access, the context and the squats before a request. */
export function settingsPage(agent: VrAgent, stack: Stack, squats: Squats): Page {
  const modes: Page = {
    title: () => t("Mode"),
    body: () => ({
      rows: DIFFICULTIES.map((difficulty) => ({
        label: DIFFICULTY_NAMES[difficulty],
        note: difficultyHint(difficulty),
        current: agent.setup()?.difficulty === difficulty,
        press: () => stack.act(async () => agent.setDifficulty(difficulty), stack.home),
      })),
    }),
  };

  const allow = (mode: AccessMode) => stack.act(() => agent.setAccess(mode), stack.home);
  const full: Page = {
    title: () => accessName("full"),
    body: () => ({
      text: accessHint("full"),
      choices: [
        { label: t("Turn on full access"), tone: "coral", press: () => allow("full") },
        { label: t("Cancel"), tone: "plum", press: stack.back },
      ],
    }),
  };
  const access: Page = {
    title: () => t("Access"),
    body: () => ({
      text: t("One setting for all projects."),
      rows: AccessModeSchema.options.map((mode) => ({
        label: accessName(mode),
        note: accessHint(mode),
        current: agent.setup()?.access === mode,
        press: () => {
          if (agent.setup()?.access === mode) stack.home();
          else if (mode === "full") stack.push(full);
          else allow(mode);
        },
      })),
    }),
  };

  const context = (): Page => {
    let nothing = false;
    return {
      title: () => t("Context"),
      body: () => ({
        text: nothing
          ? t("There is nothing to compact yet.")
          : t(
              "Compacting replaces the older messages with a short summary, so there is room to go on.",
            ),
        choices: nothing
          ? []
          : [
              {
                label: t("Compact now"),
                tone: "amber",
                press() {
                  let done = false;
                  stack.act(
                    async () => {
                      done = await agent.compact();
                    },
                    () => {
                      if (done) return stack.home();
                      nothing = true;
                      stack.render();
                    },
                  );
                },
              },
            ],
      }),
    };
  };

  return {
    title: () => t("Settings"),
    body() {
      const setup = agent.setup();
      if (!setup) return loading();
      const on = squats.get();
      return {
        rows: [
          {
            label: t("Mode"),
            value: DIFFICULTY_NAMES[setup.difficulty],
            press: () => stack.push(modes),
          },
          { label: t("Access"), value: accessName(setup.access), press: () => stack.push(access) },
          {
            label: t("Context"),
            value:
              setup.context === undefined
                ? t("Nothing yet")
                : `${Math.round(setup.context * 100)}%`,
            press: () => stack.push(context()),
          },
          {
            label: t("Squats before each request"),
            value: t(on ? "On" : "Off"),
            press() {
              squats.set(!on);
              stack.render();
            },
          },
        ],
      };
    },
  };
}
