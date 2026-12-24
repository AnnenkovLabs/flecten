import {
  AMBER,
  CODE,
  CORAL,
  createBoard,
  createTag,
  DENSITY,
  FRAME,
  INK,
  loadFonts,
  MONO,
  MOSS,
  type Paint,
  STITCH,
  STRIPS,
  type Surface,
} from "../../surface";
import type { CodeSpec } from "../protocol";
import { colours } from "./highlight";

/** Letter height of code in metres. */
export const CODE_SIZE = 0.019;
const EM = CODE_SIZE * 1000;
const ROW = EM * 1.6;
/** Where the coloured strips begin: the stitch plus one text height. */
const MARGIN = STITCH + EM;
/** Room for the removed or added sign between a strip's edge and the letters. */
const LEAD = 6;
/** Air opened above and below a lifted line, so the raised strip covers nothing. */
const AIR = ROW * 0.5;

interface Row {
  line: number;
  start: number;
  end: number;
  indent: number;
  /** Top of the row on the felt, millimetres. */
  y: number;
}

/** Long lines continue on the next row, indented, broken at a space where one is near. */
function split(lines: string[], columns: number): Omit<Row, "y">[] {
  return lines.flatMap((text, i) => {
    const rows: Omit<Row, "y">[] = [];
    const lead = text.length - text.trimStart().length;
    let start = 0;
    let indent = 0;
    while (text.length - start > columns - indent) {
      let end = start + columns - indent;
      const space = text.lastIndexOf(" ", end);
      if (space > start + (rows.length ? 4 : lead + 4)) end = space + 1;
      rows.push({ line: i + 1, start, end, indent });
      start = end;
      indent = Math.min(lead + 2, columns >> 1);
    }
    rows.push({ line: i + 1, start, end: text.length, indent });
    return rows;
  });
}

function layout(spec: CodeSpec, lifted: ReadonlySet<number>, advance: number) {
  const gutter = spec.removed.length + spec.added.length ? advance * 2 : 0;
  const columns = Math.floor(
    ((spec.width || 0.62) * 1000 - 2 * FRAME - 2 * (MARGIN + LEAD) - gutter) / advance,
  );
  const parts = split(spec.lines, columns);
  let y = MARGIN;
  const rows: Row[] = parts.map((part, i) => {
    const first = parts[i - 1]?.line !== part.line;
    if (first && lifted.has(part.line)) y += AIR;
    const row = { ...part, y };
    y += ROW;
    if (lifted.has(part.line) && parts[i + 1]?.line !== part.line) y += AIR;
    return row;
  });
  const longest = Math.max(...rows.map((r) => r.indent + r.end - r.start));
  const inner = spec.width
    ? spec.width * 1000 - 2 * FRAME
    : Math.max(200, longest * advance + gutter + 2 * (MARGIN + LEAD));
  return { rows, gutter, width: inner + 2 * FRAME, height: y + MARGIN + 2 * FRAME };
}

export interface CodeSheet {
  surface: Surface;
  /** Where line `line` sits: metres from the sheet's centre upwards. */
  lineY(line: number): number;
  /** Opens room around the lifted lines and leaves their places empty. */
  open(lifted: ReadonlySet<number>): void;
  /** The line alone on a strip of felt. */
  strip(line: number): Surface;
}

export async function codeSheet(spec: CodeSpec): Promise<CodeSheet> {
  await loadFonts(spec.lines.join("") || "a");
  const probe = document.createElement("canvas").getContext("2d")!;
  probe.font = `700 ${EM}px ${MONO}`;
  const advance = probe.measureText("0").width;
  const painted = colours(spec.lines, spec.language);
  const marked = spec.highlight.length + spec.removed.length + spec.added.length > 0;
  let lifted: ReadonlySet<number> = new Set();
  let now = layout(spec, lifted, advance);

  const mark = (line: number) =>
    spec.removed.includes(line)
      ? ([STRIPS.removed, CORAL, "\u2212"] as const)
      : spec.added.includes(line)
        ? ([STRIPS.added, MOSS, "+"] as const)
        : spec.highlight.includes(line)
          ? ([STRIPS.marked, AMBER, ""] as const)
          : undefined;

  const paint = (g: Paint["g"], w: number, row: Row, y: number, edge: number) => {
    const band = mark(row.line);
    if (band) {
      g.fillStyle = band[0];
      g.fillRect(edge, y, w - 2 * edge, ROW);
      g.fillStyle = band[1];
      g.fillRect(edge, y, 2.4, ROW);
    }
    g.font = `${band || !marked ? 700 : 500} ${EM}px ${MONO}`;
    g.textBaseline = "middle";
    g.globalAlpha = band || !marked ? 1 : 0.8;
    const text = spec.lines[row.line - 1]!;
    const x = MARGIN + LEAD + now.gutter + row.indent * advance;
    for (let i = row.start; i < row.end; i++) {
      g.fillStyle = painted[row.line - 1]![i] ?? INK;
      g.fillText(text[i]!, x + (i - row.start) * advance, y + ROW / 2);
    }
    g.globalAlpha = 1;
    if (band?.[2] && row.start === 0) {
      g.fillStyle = band[1];
      g.fillText(band[2], edge + 4, y + ROW / 2);
    }
  };

  const surface = createBoard({
    width: now.width,
    height: now.height,
    paint({ g, w }) {
      for (const row of now.rows) {
        if (!lifted.has(row.line)) {
          paint(g, w, row, row.y, MARGIN);
          continue;
        }
        // The line has left the page: its slot stays dark and the raised strip throws a shadow below it.
        g.save();
        g.shadowColor = "rgba(0,0,0,0.8)";
        g.shadowBlur = 8 * DENSITY;
        g.shadowOffsetY = 6 * DENSITY;
        g.fillStyle = "rgba(0,0,0,0.45)";
        g.fillRect(MARGIN, row.y, w - 2 * MARGIN, ROW);
        g.restore();
      }
    },
  });

  return {
    surface,
    lineY(line) {
      const own = now.rows.filter((r) => r.line === line);
      return (now.height / 2 - FRAME - (own[0]!.y + own.at(-1)!.y + ROW) / 2) / 1000;
    },
    open(next) {
      lifted = next;
      now = layout(spec, lifted, advance);
      surface.setSize(now.width, now.height);
    },
    strip(line) {
      const own = now.rows.filter((r) => r.line === line);
      return createTag({
        width: now.width - 2 * FRAME - 4 * STITCH,
        height: own.length * ROW + 7,
        paint({ g, w }) {
          g.translate(-2 * STITCH, 0);
          own.forEach((row, i) => {
            paint(g, w + 4 * STITCH, row, 3.5 + i * ROW, MARGIN);
          });
        },
      });
    },
  };
}
