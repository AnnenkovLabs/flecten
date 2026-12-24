// The measures of the track and the arches over it, which the ice, the arches and the snow share.
export const TRACK = { half: 1.3, near: -0.3, far: -70 } as const;
/** Big wooden arches over the track, their centre `y` up, spanning `span` radians of a ring of `sides`. */
export const ARCHES = {
  count: 14,
  first: -6,
  every: 5.2,
  radius: 3.5,
  y: 0.9,
  sides: 7,
  span: (280 * Math.PI) / 180,
} as const;
