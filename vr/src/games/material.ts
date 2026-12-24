import {
  CanvasTexture,
  Color,
  DoubleSide,
  FrontSide,
  RepeatWrapping,
  ShaderMaterial,
  SRGBColorSpace,
} from "three";

/**
 * One wool shader for everything the rounds draw: a fixed warm key against a blue fill and a fuzzy rim,
 * so the look does not depend on which lights the room happens to have.
 */
export function woolMaterial(map: CanvasTexture, doubleSide = false, glow = 0.1): ShaderMaterial {
  return new ShaderMaterial({
    uniforms: { map: { value: map }, glow: { value: glow } },
    vertexColors: true,
    side: doubleSide ? DoubleSide : FrontSide,
    vertexShader: /* glsl */ `
      varying vec3 vTone, vNormal, vView;
      varying vec2 vUv;
      void main() {
        vec3 tone = color.rgb;
        mat4 world = modelMatrix;
        #ifdef USE_INSTANCING
          world = modelMatrix * instanceMatrix;
        #endif
        #ifdef USE_INSTANCING_COLOR
          tone *= instanceColor;
        #endif
        vec4 at = world * vec4(position, 1.0);
        vTone = tone;
        vUv = uv;
        vNormal = mat3(world) * normal;
        vView = cameraPosition - at.xyz;
        gl_Position = projectionMatrix * viewMatrix * at;
      }`,
    fragmentShader: /* glsl */ `
      uniform sampler2D map;
      uniform float glow;
      varying vec3 vTone, vNormal, vView;
      varying vec2 vUv;
      void main() {
        // Cut faces carry their own normal, whichever way their triangles wind.
        vec3 n = normalize(vNormal);
        float key = clamp(dot(n, vec3(0.42, 0.72, 0.55)) * 0.55 + 0.5, 0.0, 1.0);
        vec3 light = mix(vec3(0.2, 0.22, 0.36), vec3(1.12, 0.93, 0.74), key * key);
        float rim = pow(1.0 - abs(dot(n, normalize(vView))), 3.0);
        vec3 wool = texture2D(map, vUv).rgb * vTone;
        gl_FragColor = vec4(wool * (light + glow) + (vTone * 0.5 + 0.06) * rim * vec3(0.7, 0.62, 0.72), 1.0);
        #include <tonemapping_fragment>
        #include <colorspace_fragment>
      }`,
  });
}

/** A grid of knit stitches, light so that vertex colours carry the hue. */
export function knitTexture(): CanvasTexture {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 256;
  // CPU-backed: an accelerated canvas comes back black after a GPU reset.
  const g = canvas.getContext("2d", { willReadFrequently: true })!;
  g.fillStyle = "#c4c4c4";
  g.fillRect(0, 0, 256, 256);
  g.lineCap = "round";
  for (let row = -1; row < 13; row++) {
    for (let col = 0; col < 7; col++) {
      const x = col * (256 / 7) + 256 / 14;
      const y = row * 21.4;
      for (const side of [-1, 1]) {
        g.strokeStyle = "rgba(70,60,70,0.34)";
        g.lineWidth = 15;
        g.beginPath();
        g.moveTo(x + side * 12, y + 3);
        g.lineTo(x + side * 5, y + 25);
        g.stroke();
        g.strokeStyle = "#f4f4f4";
        g.lineWidth = 10;
        g.beginPath();
        g.moveTo(x + side * 11, y + 2);
        g.lineTo(x + side * 4, y + 22);
        g.stroke();
      }
    }
  }
  // The flat spot that clay and bare strands read.
  g.fillStyle = "#e6e6e6";
  g.fillRect(0, 0, 8, 8);
  const map = new CanvasTexture(canvas);
  map.colorSpace = SRGBColorSpace;
  map.anisotropy = 4;
  return map;
}

/** Long streaks of wood grain. */
export function woodTexture(): CanvasTexture {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 128;
  const g = canvas.getContext("2d", { willReadFrequently: true })!;
  g.fillStyle = "#dcd4cc";
  g.fillRect(0, 0, 128, 128);
  for (let i = 0; i < 70; i++) {
    const x = (i * 47) % 128;
    g.strokeStyle = i % 3 ? "rgba(90,50,30,0.22)" : "rgba(255,240,220,0.35)";
    g.lineWidth = 1 + (i % 4);
    g.beginPath();
    g.moveTo(x, 0);
    g.bezierCurveTo(x + 5, 40, x - 5, 88, x, 128);
    g.stroke();
  }
  const map = new CanvasTexture(canvas);
  map.colorSpace = SRGBColorSpace;
  map.wrapS = map.wrapT = RepeatWrapping;
  return map;
}

export const WOOL = {
  iris: new Color(0xa48be0),
  amber: new Color(0xe8a45c),
  cream: new Color(0xfff0da),
  coral: new Color(0xe2705f),
  moss: new Color(0x8fae7a),
  gold: new Color(0xffcf4d),
  oak: new Color(0xa8703f),
  ink: new Color(0x2a2330),
  grey: new Color(0x8d8c96),
  blue: new Color(0x6f9bc4),
} as const;
/** Left hand is 0, right is 1. */
export const HAND_TONE = [WOOL.iris, WOOL.amber] as const;
