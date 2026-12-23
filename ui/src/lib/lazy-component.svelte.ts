import type { Component } from "svelte";

/** A component whose code loads the first time `needed` is true, and then stays. */
export function lazyComponent<Loaded extends Component<never>>(
  needed: () => unknown,
  load: () => Promise<{ default: Loaded }>,
): { readonly current: Loaded | null } {
  let loaded = $state.raw<Loaded | null>(null);
  $effect(() => {
    if (needed() && !loaded) void load().then((module) => (loaded = module.default));
  });
  return {
    get current() {
      return loaded;
    },
  };
}
