import { type ContextMessage, estimateMessages, PROFILE_4 } from "../../context";

/**
 * Cut point inside the current page for ladder step 4. The tail starts at an assistant
 * message, so every kept tool result still follows its call.
 */
export function deepCutIndex(messages: readonly ContextMessage[], keepTokens: number): number {
  let kept = 0;
  let index = messages.length;
  while (index > 1) {
    const message = messages[index - 1];
    if (!message) break;
    const cost = estimateMessages([message], PROFILE_4).tokens;
    if (kept + cost > keepTokens && index < messages.length) break;
    kept += cost;
    index -= 1;
  }
  while (index < messages.length && messages[index]?.role !== "assistant") index += 1;
  if (index < messages.length) return Math.max(1, index);
  for (let back = messages.length - 1; back >= 1; back -= 1) {
    if (messages[back]?.role !== "tool") return back;
  }
  return messages.length;
}

/**
 * Finds a safe boundary around the midpoint (~50% of message tokens) for Stage 1 overflow
 * recovery: the older half is summarized while the newer half stays verbatim. Never cuts
 * immediately before a `tool` message so tool results stay paired with their assistant call.
 */
export function halfCutIndex(messages: readonly ContextMessage[]): number {
  if (messages.length <= 1) return 0;
  const costs = messages.map((message) => estimateMessages([message], PROFILE_4).tokens);
  const total = costs.reduce((sum, cost) => sum + cost, 0);
  const half = Math.max(1, Math.floor(total / 2));

  let seen = 0;
  let split = 1;
  for (let i = 0; i < messages.length; i += 1) {
    seen += costs[i] ?? 0;
    if (seen >= half) {
      split = Math.max(1, i + 1);
      break;
    }
  }
  if (split >= messages.length) split = messages.length - 1;

  // Prefer advancing past trailing tool results so the current assistant+tool turn stays intact.
  let forward = split;
  while (forward < messages.length && messages[forward]?.role === "tool") forward += 1;
  if (forward < messages.length && forward >= 1) return forward;

  // If the entire tail is tool results, walk backward to the nearest non-tool boundary.
  for (let back = split - 1; back >= 1; back -= 1) {
    if (messages[back]?.role !== "tool") return back;
  }
  return 0;
}
