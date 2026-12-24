// Knitted wool for the gloves: the app's painted light, with stitches laid out on the glove's rest pose.
import type { MeshMatcapMaterial } from "three";
import { matte } from "../desk/materials";

const vertex = /* glsl */ `#include <common>
  attribute vec4 knit;
  varying vec4 vKnit;
  varying vec3 vRest, vRestNormal;`;

/**
 * The stocking stitch of the star (mascot/material.ts), in metres. It runs round a digit and along it,
 * lies flat over the hand in the rest pose, and turns into an even rib on the cuff.
 */
const fragment = /* glsl */ `#include <common>
  varying vec4 vKnit;
  varying vec3 vRest, vRestNormal;
  const vec2 CELL = vec2(0.0048, 0.0043);
  const float COLUMNS = 19.0;
  const float RIBS = 22.0;

  float loops(vec2 c) {
    vec2 f = fract(c);
    float x = abs(f.x - 0.5);
    float loop = sin(fract(f.y - x * 1.3) * PI);
    float column = sin(clamp(x * 2.0, 0.0, 1.0) * PI);
    return loop * (0.45 + 0.55 * column) - 0.45;
  }

  float stitches() {
    // Gone before it could shimmer.
    float fade = 1.0 - smoothstep(0.35, 0.9, length(fwidth(vRest)) / CELL.y);
    float around = atan(vKnit.x, vKnit.y) / (2.0 * PI);
    if (vKnit.w < -0.5) {
      float rib = around * RIBS;
      float ridge = sqrt(0.5 + 0.5 * cos(fract(rib) * 2.0 * PI));
      float yarn = loops(vec2(fract(rib) * 2.0, vKnit.z / CELL.y));
      return mix(1.0, 0.68 + 0.42 * ridge + 0.14 * yarn, fade);
    }
    vec3 w = pow(abs(normalize(vRestNormal)), vec3(8.0));
    w /= w.x + w.y + w.z;
    float flat_ = loops(vec2(vRest.x, -vRest.z) / CELL) * w.y
      + loops(vec2(vRest.y, -vRest.z) / CELL) * w.x
      + loops(vRest.xy / CELL) * w.z;
    float round_ = loops(vec2(around * COLUMNS, vKnit.z / CELL.y));
    return 1.0 + mix(flat_, round_, clamp(vKnit.w, 0.0, 1.0)) * 0.36 * fade;
  }`;

export function knitMaterial(): MeshMatcapMaterial {
  const material = matte(0xffffff).clone();
  material.vertexColors = true;
  material.onBeforeCompile = (shader) => {
    shader.vertexShader = shader.vertexShader
      .replace("#include <common>", vertex)
      .replace(
        "#include <begin_vertex>",
        "#include <begin_vertex>\n vKnit = knit; vRest = position; vRestNormal = normal;",
      );
    shader.fragmentShader = shader.fragmentShader
      .replace("#include <common>", fragment)
      .replace(
        "#include <color_fragment>",
        "#include <color_fragment>\n diffuseColor.rgb *= stitches();",
      )
      // The soft sheen along the outline that the plush things have.
      .replace(
        "#include <opaque_fragment>",
        "outgoingLight += vec3(0.11, 0.08, 0.17) * pow(1.0 - abs(normal.z), 2.0);\n #include <opaque_fragment>",
      );
  };
  material.customProgramCacheKey = () => "glove-knit";
  return material;
}
