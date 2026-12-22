// The burn: a mask and a hot edge, both drawn once on a canvas. A ragged edge sweeps across a line in 400 ms.
// The mask is opaque on the right of the edge and clear on the left; sliding it from 100% to 0% eats the line from the left.
let cached: { mask: string; edge: string } | null = null;

export function burnImages() {
  if (cached) return cached;
  const W = 1024, H = 96, mid = W / 2, seed = Math.random() * 100;
  const edgeAt = (y: number) => {
    const a = Math.sin(y * 0.31 + seed) * 7 + Math.sin(y * 0.97 + seed * 2) * 4 + Math.sin(y * 2.3 + seed * 3) * 2.2;
    return mid + a;
  };
  const mask = document.createElement("canvas");
  mask.width = W;
  mask.height = H;
  const m = mask.getContext("2d")!;
  const edge = document.createElement("canvas");
  edge.width = W;
  edge.height = H;
  const e = edge.getContext("2d")!;
  for (let y = 0; y < H; y++) {
    const x = edgeAt(y);
    m.fillStyle = "#000";
    m.fillRect(x, y, W - x, 1);
    // hot band on the intact side of the front: white at the edge, then gold, flame, ember, coal
    const g = e.createLinearGradient(x - 3, 0, x + 28, 0);
    g.addColorStop(0, "rgba(255,244,220,1)");
    g.addColorStop(0.2, "#FFC06A");
    g.addColorStop(0.5, "#FF7A2F");
    g.addColorStop(0.8, "rgba(217,72,15,.55)");
    g.addColorStop(1, "rgba(122,27,12,0)");
    e.fillStyle = g;
    e.fillRect(x - 3, y, 31, 1);
  }
  cached = { mask: `url(${mask.toDataURL()})`, edge: `url(${edge.toDataURL()})` };
  return cached;
}
