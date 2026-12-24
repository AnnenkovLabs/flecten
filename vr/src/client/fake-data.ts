import type { ModelChoice } from "../../../shared/model-choice";
import type { ChatRow, Project, Wire } from "./types";

export const FAKE_PROJECTS: Project[] = [
  { path: "/demo/shop", name: "shop", projectless: false },
  { path: "/demo/game", name: "game", projectless: false },
];

export const FAKE_DEFAULT: ModelChoice = { provider: "anthropic", model: "claude-opus-5.6" };

const regularLevels = ["low", "medium", "high"];
const openAiLevels = [...regularLevels, "xhigh"];

export const FAKE_PROVIDERS = [
  {
    id: "anthropic",
    name: "Anthropic",
    models: {
      "claude-opus-5.6": { name: "Claude Opus 5.6", reasoningLevels: [...regularLevels, "max"] },
      "claude-sonnet-5.6": { name: "Claude Sonnet 5.6", reasoningLevels: regularLevels },
      "claude-haiku-5.5": { name: "Claude Haiku 5.5", reasoning: false },
    },
  },
  {
    id: "openai",
    name: "OpenAI",
    models: {
      "gpt-6-sol": { name: "GPT-6 Sol", reasoningLevels: openAiLevels },
      "gpt-6-astra": { name: "GPT-6 Astra", reasoningLevels: openAiLevels },
    },
  },
  {
    id: "local",
    name: "Local",
    models: Object.fromEntries(
      Array.from({ length: 14 }, (_, i) => [
        `local-${i + 1}`,
        { name: `Local model ${i + 1}`, reasoning: false },
      ]),
    ),
  },
];

const TITLES = [
  "Faster payment",
  "Cart totals",
  "Order receipts",
  "Product search",
  "Stock counts",
  "Shipping rates",
  "Coupon expiry",
  "Guest checkout",
  "Product photos",
  "Return labels",
  "Address suggestions",
  "Tax rounding",
  "Order tracking",
  "Sale prices",
  "Gift cards",
  "Mobile catalog",
  "Saved addresses",
  "Product variants",
  "Invoice downloads",
  "Wishlist sharing",
  "Category filters",
  "Backorder emails",
  "Store pickup",
  "Discount stacking",
  "Refund status",
  "Vendor inventory",
  "Checkout analytics",
];

export interface FakeChat extends ChatRow {
  events: Wire[];
  choice?: ModelChoice;
  context?: number;
}

function messages(title: string): Wire[] {
  return [
    {
      type: "session.started",
      prompt: `Can we take a look at ${title.toLowerCase()}?`,
      difficulty: "standard",
    },
    {
      type: "message.finished",
      text: "I'll check the storefront and the order flow.",
      toolCalls: [],
    },
    { type: "steer.applied", text: "Please check it on mobile as well." },
    {
      type: "message.finished",
      text: "I found the same issue on mobile and desktop.",
      toolCalls: [],
    },
    { type: "session.started", prompt: "Can you verify the fix?" },
    { type: "message.finished", text: "The checkout tests now cover both paths.", toolCalls: [] },
  ];
}

/** A few from today, some from the days before, the rest over the last months. */
function worked(index: number): Date {
  const days = index < 4 ? 0 : index < 9 ? index - 3 : 7 + (index - 9) * 6;
  return new Date(Date.now() - days * 86_400_000 - index * 60_000);
}

export function fakeChats(): Map<string, FakeChat> {
  return new Map(
    TITLES.map((title, index): [string, FakeChat] => {
      const id = `s_${index + 1}`;
      return [
        id,
        { id, title, running: index === 1, updated: worked(index), events: messages(title) },
      ];
    }).reverse(),
  );
}
