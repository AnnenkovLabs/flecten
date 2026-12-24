import { CustomBlending, OneFactor, ZeroFactor } from "three";

/** Shared shader ending: tone map, colour space, then half a step of noise against banding. */
export const FINISH = /* glsl */ `
  #include <tonemapping_fragment>
  #include <colorspace_fragment>
  gl_FragColor.rgb += (fract(52.9829189 * fract(dot(gl_FragCoord.xy, vec2(0.06711056, 0.00583715)))) - 0.5) / 255.0;
`;
/**
 * Soft edges from alpha without any blending or sorting. The colour goes in as it is and the canvas keeps
 * its own alpha: a fur edge that wrote its alpha there shows burnt out in captures and see-through in AR.
 */
export const COVERAGE = {
  alphaToCoverage: true,
  blending: CustomBlending,
  blendSrc: OneFactor,
  blendDst: ZeroFactor,
  blendSrcAlpha: ZeroFactor,
  blendDstAlpha: OneFactor,
} as const;
/** Baked light is stored as sqrt(light / RANGE). */
export const RANGE = 4;
