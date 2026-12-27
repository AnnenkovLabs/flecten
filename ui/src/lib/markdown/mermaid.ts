import { sanitizeSvg } from "./sanitize";
import { sketchShapes } from "./sketch";

/** Scripts that Excalifont does not cover fall back to the interface font. */
const DIAGRAM_FONT = '"Excalifont", "Manrope", system-ui, sans-serif';

/**
 * The palette of Excalidraw on its light and its dark canvas. `light-dark()` follows the colour scheme of the
 * active theme, so a diagram that is already drawn changes with it.
 */
const INK = "light-dark(#1e1e1e, #e3e3e3)";
const GRAY = "light-dark(#868e96, #8b8f93)";
const PALE = "light-dark(#e9ecef, #2b2e31)";
const BLUE = "light-dark(#a5d8ff, #154163)";
const GREEN = "light-dark(#b2f2bb, #0b4a16)";
const YELLOW = "light-dark(#ffec99, #4a3800)";
const RED = "light-dark(#ffc9c9, #5b2d2d)";
const VIOLET = "light-dark(#d0bfff, #493b72)";
const ORANGE = "light-dark(#ffd8a8, #4d2b02)";
const TEAL = "light-dark(#96f2d7, #00422b)";
const PINK = "light-dark(#eebefa, #5a3164)";
const SERIES = [BLUE, GREEN, YELLOW, VIOLET, RED, TEAL, ORANGE, PINK];

const numbered = (name: string, first: number, colors: string[]) =>
  Object.fromEntries(colors.map((color, index) => [`${name}${index + first}`, color]));

const THEME_VARIABLES = {
  fontFamily: DIAGRAM_FONT,
  primaryColor: BLUE,
  primaryTextColor: INK,
  primaryBorderColor: INK,
  secondaryColor: GREEN,
  secondaryTextColor: INK,
  tertiaryColor: PALE,
  tertiaryTextColor: INK,
  textColor: INK,
  titleColor: INK,
  lineColor: INK,
  nodeTextColor: INK,
  clusterBkg: PALE,
  clusterBorder: GRAY,
  flowchartEdgeLabelColor: INK,
  noteBkgColor: YELLOW,
  noteBorderColor: INK,
  noteTextColor: INK,
  activationBkgColor: VIOLET,
  activationBorderColor: INK,
  actorLineColor: GRAY,
  labelBoxBkgColor: GREEN,
  rowOdd: PALE,
  rowEven: PALE,
  erMarkerFill: PALE,
  erRowOddTextColor: INK,
  erRowEvenTextColor: INK,
  erEdgeLabelColor: INK,
  pieStrokeColor: INK,
  pieOuterStrokeColor: INK,
  pieOpacity: "1",
  activeTaskBkgColor: GREEN,
  activeTaskBorderColor: INK,
  doneTaskBkgColor: PALE,
  doneTaskBorderColor: GRAY,
  critBkgColor: RED,
  critBorderColor: INK,
  critTextColor: INK,
  gridColor: GRAY,
  sectionBkgColor: "transparent",
  faceColor: YELLOW,
  ...numbered("pie", 1, SERIES),
  ...numbered("fillType", 0, SERIES),
  cScale: SERIES,
  cScaleLabel: SERIES.map(() => INK),
  cScaleInv: SERIES.map(() => INK),
  git: SERIES,
  gitBranchLabel: SERIES.map(() => INK),
  gitInv: SERIES.map(() => INK),
  // Chart lines are thin, so they take the stroke colours of Excalidraw, not its fills.
  plotColorArray: ["#1971c2", "#2f9e44", "#f08c00", "#9c36b5", "#e03131", "#0c8599"],
};

type MermaidRenderer = typeof import("mermaid").default;

let pipeline: Promise<MermaidRenderer> | null = null;

/**
 * Labels are plain SVG text: HTML labels live in foreignObject, which sanitizeSvg removes, and
 * the diagram would come out as empty boxes.
 */
export const MERMAID_CONFIG = {
  startOnLoad: false,
  securityLevel: "strict",
  theme: "base",
  htmlLabels: false,
  handDrawn: true,
  fontFamily: DIAGRAM_FONT,
  themeVariables: THEME_VARIABLES,
  journey: { actorColours: SERIES },
} as const;

function loadRenderer(): Promise<MermaidRenderer> {
  pipeline ??= Promise.all([import("mermaid"), import("@mermaid-js/plugin-hand-drawn")]).then(
    async ([{ default: mermaid }, { handDrawn }]) => {
      await mermaid.registerPlugins([handDrawn]);
      mermaid.initialize(MERMAID_CONFIG);
      return mermaid;
    },
  );
  return pipeline;
}

export async function renderMermaid(source: string, id: string): Promise<string | null> {
  const mermaid = await loadRenderer();
  const { svg } = await mermaid.render(id, source);
  return sanitizeSvg(sketchShapes(svg));
}
