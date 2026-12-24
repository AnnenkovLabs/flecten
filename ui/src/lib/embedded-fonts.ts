import manropeCyrillic from "../assets/fonts/manrope-cyrillic.woff2?url";
import manropeLatin from "../assets/fonts/manrope-latin.woff2?url";

const CYRILLIC_RANGE = "U+0301, U+0400-045F, U+0490-0491, U+04B0-04B1, U+2116";
const LATIN_RANGE =
  "U+0000-00FF, U+0131, U+0152-0153, U+02BB-02BC, U+02C6, U+02DA, U+02DC, U+0304, U+0308, U+0329, U+2000-206F, U+20AC, U+2122, U+2191, U+2193, U+2212, U+2215, U+FEFF, U+FFFD";

function base64(data: ArrayBuffer): string {
  const bytes = new Uint8Array(data);
  let binary = "";
  for (let index = 0; index < bytes.length; index += 0x8000) {
    binary += String.fromCharCode(...bytes.subarray(index, index + 0x8000));
  }
  return btoa(binary);
}

async function fontFace(url: string, range: string): Promise<string> {
  try {
    const response = await fetch(url);
    if (!response.ok) return "";
    const data = await response.arrayBuffer();
    return `@font-face{font-family:"Manrope";src:url(data:font/woff2;base64,${base64(data)}) format("woff2");font-weight:200 800;font-style:normal;font-display:block;unicode-range:${range}}`;
  } catch {
    return "";
  }
}

let faces: Promise<string> | undefined;

/** A sandboxed frame cannot reach the font files of the app, so Manrope travels inside its CSS. */
export function embeddedFontCss(): Promise<string> {
  faces ??= Promise.all([
    fontFace(manropeCyrillic, CYRILLIC_RANGE),
    fontFace(manropeLatin, LATIN_RANGE),
  ]).then((loaded) => loaded.join(""));
  return faces;
}
