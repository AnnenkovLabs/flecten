/**
 * One curve and one exposure for the whole picture, so a felt board and the wool look like the same photograph.
 * The host calls `applyLook(renderer)` before the first frame. Built-in materials follow by themselves; a
 * hand-written fragment shader ends with `${FINISH}` from ./glsl.
 */
import { CustomToneMapping, ShaderChunk, type WebGLRenderer } from "three";

const EXPOSURE = 1.12;

/**
 * Neutral highlights, a violet breath in the shadows, a little less than full saturation in between. The breath
 * multiplies: black has to stay black, or every additive halo shows as a violet square.
 */
const CURVE = /* glsl */ `vec3 CustomToneMapping( vec3 color ) {
  vec3 c = NeutralToneMapping( color );
  float l = dot( c, vec3( 0.2126, 0.7152, 0.0722 ) );
  c *= mix( vec3( 1.2, 1.05, 1.6 ), vec3( 1.0 ), smoothstep( 0.0, 0.2, l ) );
  return mix( vec3( l ), c, 0.95 );
}`;

export function applyLook(renderer: WebGLRenderer): void {
  ShaderChunk.tonemapping_pars_fragment = ShaderChunk.tonemapping_pars_fragment.replace(
    "vec3 CustomToneMapping( vec3 color ) { return color; }",
    CURVE,
  );
  renderer.toneMapping = CustomToneMapping;
  renderer.toneMappingExposure = EXPOSURE;
}
