// The recorded sounds of the blades: one file of half-second slots, mixed by scripts/cuts.py.

/** Seconds into a cube's slot at which the blade bites; the swing is heard coming before it. */
export const BITE = 0.08;
const SLOT = 0.5;

/** How many takes of each lie in the file, in this order. */
export const SLOTS = { cube: 8, cutSoft: 3, cutCrisp: 3, cutShell: 3, splat: 3 } as const;
export type Cut = keyof typeof SLOTS;

export type Cuts = Partial<Record<Cut, readonly AudioBuffer[]>>;

/** Filled once the file is there; a cut before that is silent. */
export function loadCuts(context: BaseAudioContext): Cuts {
  const cuts: Cuts = {};
  void fetch(new URL("./cuts.ogg", import.meta.url))
    .then((file) => file.arrayBuffer())
    .then((bytes) => context.decodeAudioData(bytes))
    .then((all) => {
      const length = Math.round(all.sampleRate * SLOT);
      const data = all.getChannelData(0);
      let slot = 0;
      for (const [name, takes] of Object.entries(SLOTS) as Array<[Cut, number]>)
        cuts[name] = Array.from({ length: takes }, () => {
          const one = context.createBuffer(1, length, all.sampleRate);
          one.copyToChannel(data.subarray(slot * length, ++slot * length), 0);
          return one;
        });
    });
  return cuts;
}
