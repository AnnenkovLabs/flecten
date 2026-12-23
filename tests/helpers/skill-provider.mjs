/** Answers the harness's own skill requests; every other request goes to the next responder. */
export function skillReply(system) {
  if (system.startsWith("# Skill Scout"))
    return {
      candidates: [{ skill: "release", reason: "The task ships a new version.", apply: true }],
    };
  if (system.startsWith("# Skill card writer"))
    return {
      situations: ["The user wants to ship a version"],
      changes: "Adds a canary check before the rollout.",
      notFor: ["Local builds"],
      closest: [{ skill: "changelog", difference: "Writes notes, ships nothing." }],
      when: "Use when the user wants to ship a new version.",
    };
  return undefined;
}
