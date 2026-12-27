import rough from "roughjs";

// The same pen as in @mermaid-js/plugin-hand-drawn. A fixed seed draws the same diagram the same way every time.
const SHAPE = {
  seed: 1,
  roughness: 0.7,
  fillStyle: "hachure",
  fillWeight: 1.5,
  hachureGap: 1.5,
};
const LINE = { seed: 1, roughness: 0.3 };

const SVG = "http://www.w3.org/2000/svg";
const generator = rough.generator();

/** Mermaid puts the paint on the shape or on the group around it. */
function paint(shape: Element, name: "fill" | "stroke"): string {
  return shape.closest(`[${name}]`)?.getAttribute(name) ?? "none";
}

function outline(shape: Element) {
  const at = (name: string): number => Number(shape.getAttribute(name) ?? 0);
  const fill = paint(shape, "fill");
  const options = fill === "none" ? { ...SHAPE } : { ...SHAPE, fill };
  if (shape instanceof SVGLineElement) {
    return generator.line(at("x1"), at("y1"), at("x2"), at("y2"), LINE);
  }
  if (shape instanceof SVGRectElement) {
    return generator.rectangle(at("x"), at("y"), at("width"), at("height"), options);
  }
  if (shape instanceof SVGCircleElement) {
    return generator.circle(at("cx"), at("cy"), at("r") * 2, options);
  }
  if (shape instanceof SVGPolygonElement) {
    const corners = Array.from(shape.points, ({ x, y }): [number, number] => [x, y]);
    return generator.polygon(corners, options);
  }
  return null;
}

/**
 * The hand-drawn plugin of Mermaid sketches graphs only. The straight shapes it leaves, such as those of
 * sequence diagrams, are redrawn here with the same pen.
 */
export function sketchShapes(svg: string): string {
  const board = new DOMParser().parseFromString(svg, "image/svg+xml");
  for (const shape of board.querySelectorAll("line, rect, circle, polygon:not(.arrowhead)")) {
    const stroke = paint(shape, "stroke");
    const drawing = stroke === "none" ? null : outline(shape);
    if (!drawing) continue;
    const fill = paint(shape, "fill");
    const paths = drawing.sets.map((set) => {
      const path = board.createElementNS(SVG, "path");
      const edge = set.type === "path";
      for (const name of edge
        ? ["class", "transform", "stroke-width", "stroke-dasharray"]
        : ["transform"]) {
        const value = shape.getAttribute(name);
        if (value !== null) path.setAttribute(name, value);
      }
      if (!edge) path.setAttribute("stroke-width", String(SHAPE.fillWeight));
      path.setAttribute("d", generator.opsToPath(set, 2));
      path.setAttribute("fill", "none");
      path.setAttribute("stroke", edge ? stroke : fill);
      return path;
    });
    shape.after(...paths);
    if (drawing.sets.length === 1) {
      shape.remove();
      continue;
    }
    // Hatching has gaps: the plain shape stays under it as paper, so the lines behind do not show through.
    shape.setAttribute("fill", "var(--mermaid-background)");
    shape.setAttribute("stroke", "none");
  }
  return new XMLSerializer().serializeToString(board);
}
