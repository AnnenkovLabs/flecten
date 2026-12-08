// Clean 1:1 pixel grammar for Clawd, Octo, and day/night habitat props (PX = 3).
export type MascotId = "clawd" | "octo";
export type MascotMood = "idle" | "working" | "happy" | "sleep";
export type HabitatKind = "coffee" | "cactus" | "lantern" | "crystal";

export interface MascotState {
  id: MascotId;
  x: number; // 0..1 normalized horizontal position along composer rim
  jumpY: number;
  vy: number;
  mood: MascotMood;
  blinkTicks: number;
  happyFrames: number;
  heartTimer: number;
  petCount: number;
  aurora: boolean;
  lookX: -1 | 0 | 1;
  wanderTarget: number | null;
  stackedOn: MascotId | null;
}

export const PIXEL = 3;
export const MASCOT_COLS = 16;
export const MASCOT_ROWS = 11;
export const MASCOT_W = MASCOT_COLS * PIXEL; // 48px
export const MASCOT_H = MASCOT_ROWS * PIXEL; // 33px

const PALETTE: Record<
  MascotId,
  { main: string; shade: string; lite: string; eye: string; glow: string }
> = {
  clawd: {
    main: "#d97757",
    shade: "#bf684c",
    lite: "#e48a6b",
    eye: "#141413",
    glow: "rgba(217, 119, 87, 0.28)",
  },
  octo: {
    main: "#947fd6",
    shade: "#735eb5",
    lite: "#a692e4",
    eye: "#141413",
    glow: "rgba(148, 127, 214, 0.28)",
  },
};

const CLAWD_OPEN = [
  "................",
  "..############..",
  "..############..",
  "..##o######o##..",
  "..##o######o##..",
  "..############..",
  "################",
  "################",
  "..############..",
  "...#.#....#.#...",
  "...#.#....#.#...",
];

const CLAWD_BLINK = [
  "................",
  "..############..",
  "..############..",
  "..############..",
  "..#ss######ss#..",
  "..############..",
  "################",
  "################",
  "..############..",
  "...#.#....#.#...",
  "...#.#....#.#...",
];

const CLAWD_HAPPY = [
  "................",
  "..############..",
  "..############..",
  "..##o######o##..",
  "..#o#o####o#o#..",
  "..############..",
  "##..########..##",
  "################",
  "..############..",
  "...#.#....#.#...",
  "................",
];

const CLAWD_WALK = [
  "................",
  "..############..",
  "..############..",
  "..##o######o##..",
  "..##o######o##..",
  "..############..",
  "################",
  "################",
  "..############..",
  "...#.s....#.s...",
  "...#......#.....",
];

const OCTO_OPEN = [
  "..#..........#..",
  "..##........##..",
  "..############..",
  "..############..",
  "..##o######o##.s",
  "..##o######o##.#",
  "..############.#",
  "..##############",
  "..############..",
  "...#.#....#.#...",
  "...#.#....#.#...",
];

const OCTO_SWAY = [
  "..#..........#..",
  "..##........##..",
  "..############..",
  "..############..",
  "..##o######o##.#",
  "..##o######o##.#",
  "..############s#",
  "..#############.",
  "..############..",
  "...#.#....#.#...",
  "...#.#....#.#...",
];

const OCTO_BLINK = [
  "..#..........#..",
  "..##........##..",
  "..############..",
  "..############..",
  "..############.s",
  "..#ss######ss#.#",
  "..############.#",
  "..##############",
  "..############..",
  "...#.#....#.#...",
  "...#.#....#.#...",
];

const OCTO_HAPPY = [
  "..#..........#..",
  "..##........##..",
  "..############..",
  "..############..",
  "..##o######o##.#",
  "..#o#o####o#o#.#",
  "..############s#",
  "..##############",
  "..############..",
  "...#.#....#.#...",
  "................",
];

const OCTO_WALK = [
  "..#..........#..",
  "..##........##..",
  "..############..",
  "..############..",
  "..##o######o##.#",
  "..##o######o##.#",
  "..############s#",
  "..#############.",
  "..############..",
  "...#.s....#.s...",
  "...#......#.....",
];

const HABITAT_PAL: Record<string, string> = {
  P: "#f28aa0",
  G: "#58b878",
  l: "#3d8759",
  n: "#8b5e3c",
  y: "#f2b84b",
  V: "#fff1dc",
  f: "#e07b42",
  k: "#9c958c",
  w: "#f4efe8",
  c: "#d8d1c7",
  m: "rgba(218, 228, 255, 0.45)",
  E: "#d6e8ff",
  A: "#58b8ff",
  K: "#9b72f2",
  C: "#3868c8",
  Z: "#2d3345",
};

const HABITAT_SPRITES: Record<HabitatKind, string[]> = {
  coffee: ["..m.m...", "...m.m..", ".wccnw..", ".wcccww.", ".wccc.w.", ".wcccww.", ".kwwwwk."],
  cactus: ["...P....", "..lGl...", "l.lGl...", "lGlGl.l.", "..lGlGl.", ".nnnnn..", "..nnn..."],
  lantern: ["..kkk...", "..yyyy..", ".l.VV.l.", ".lVyyVl.", ".l.ff.l.", "..yyyy..", ".nnnnnn."],
  crystal: ["...E....", "..EAK...", ".EEAK...", ".AKAAKE.", ".AKCAKA.", ".CKCCKC.", ".ZZZZZZ."],
};

export function resolveHabitatKind(hour = new Date().getHours()): HabitatKind {
  if (hour >= 6 && hour < 11) return "coffee";
  if (hour >= 11 && hour < 17) return "cactus";
  if (hour >= 17 && hour < 21) return "lantern";
  return "crystal";
}

export function createDefaultMascots(): [MascotState, MascotState] {
  return [
    {
      id: "clawd",
      x: 0.78,
      jumpY: 0,
      vy: 0,
      mood: "idle",
      blinkTicks: 0,
      happyFrames: 0,
      heartTimer: 0,
      petCount: 0,
      aurora: false,
      lookX: 0,
      wanderTarget: null,
      stackedOn: null,
    },
    {
      id: "octo",
      x: 0.89,
      jumpY: 0,
      vy: 0,
      mood: "idle",
      blinkTicks: 0,
      happyFrames: 0,
      heartTimer: 0,
      petCount: 0,
      aurora: false,
      lookX: 0,
      wanderTarget: null,
      stackedOn: null,
    },
  ];
}

export function stepMascots(
  mascots: MascotState[],
  input: { running: boolean; idleSeconds: number; tick: number },
): void {
  for (let i = 0; i < mascots.length; i++) {
    const m = mascots[i];
    if (!m) continue;

    if (m.jumpY < 0 || m.vy !== 0) {
      m.jumpY += m.vy;
      m.vy += 1.65;
      if (m.jumpY >= 0) {
        m.jumpY = 0;
        m.vy = 0;
      }
    }

    if (m.happyFrames > 0) m.happyFrames -= 1;
    if (m.heartTimer > 0) m.heartTimer -= 1;
    if (m.blinkTicks > 0) {
      m.blinkTicks -= 1;
    } else if ((input.tick + i * 29) % 52 === 0 && !input.running && m.happyFrames === 0) {
      m.blinkTicks = 2;
    }

    if (m.happyFrames > 0) {
      m.mood = "happy";
    } else if (input.running) {
      m.mood = "working";
    } else if (input.idleSeconds > 24) {
      m.mood = "sleep";
    } else {
      m.mood = "idle";
      // Subtle occasional idle stroll along the rim when grounded and awake.
      if (!m.stackedOn && m.wanderTarget === null && (input.tick + i * 73) % 140 === 0) {
        const delta = ((input.tick * (i + 3)) % 2 === 0 ? 1 : -1) * 0.045;
        m.wanderTarget = Math.max(0.14, Math.min(0.94, m.x + delta));
      }
      if (m.wanderTarget !== null && !m.stackedOn) {
        const diff = m.wanderTarget - m.x;
        if (Math.abs(diff) < 0.004) {
          m.x = m.wanderTarget;
          m.wanderTarget = null;
        } else {
          m.x += Math.sign(diff) * 0.0035;
        }
      }
    }
  }
}

function selectSprite(mascot: MascotState, tick: number): string[] {
  const alt = Math.floor(tick / 4) % 2 === 1;
  const walking = mascot.mood === "working" || mascot.wanderTarget !== null;
  if (mascot.id === "clawd") {
    if (mascot.mood === "happy") return CLAWD_HAPPY;
    if (mascot.mood === "sleep" || mascot.blinkTicks > 0) return CLAWD_BLINK;
    if (walking && alt) return CLAWD_WALK;
    return CLAWD_OPEN;
  }
  if (mascot.mood === "happy") return OCTO_HAPPY;
  if (mascot.mood === "sleep" || mascot.blinkTicks > 0) return OCTO_BLINK;
  if (walking && alt) return OCTO_WALK;
  return Math.floor(tick / 10) % 2 === 1 ? OCTO_SWAY : OCTO_OPEN;
}

function auroraColor(col: number, row: number, tick: number): string {
  const stops = ["#ff5f85", "#f6bd60", "#5cd6a0", "#4f9cff", "#9b72f2"];
  const idx = Math.abs(Math.floor((col + row * 1.4 - tick * 0.45) * 0.45)) % stops.length;
  return stops[idx] ?? "#947fd6";
}

export function drawHabitatProp(
  ctx: CanvasRenderingContext2D,
  kind: HabitatKind,
  tick: number,
  originX: number,
  baseY: number,
): void {
  const rows = HABITAT_SPRITES[kind];
  const h = rows.length * PIXEL;
  const w = (rows[0]?.length ?? 8) * PIXEL;
  const leftX = Math.round(originX);
  const topY = Math.round(baseY - h);

  // Soft 2-layer breathing habitat glow for lantern and crystal props.
  if (kind === "lantern" || kind === "crystal") {
    const breath = 0.78 + 0.22 * Math.sin(tick * 0.14);
    const cx = leftX + w * 0.5;
    const cy = topY + h * 0.45;
    const glow = ctx.createRadialGradient(cx, cy, 2, cx, cy, 26);
    if (kind === "lantern") {
      glow.addColorStop(0, `rgba(246, 189, 96, ${(0.34 * breath).toFixed(3)})`);
      glow.addColorStop(0.55, `rgba(217, 119, 6, ${(0.12 * breath).toFixed(3)})`);
      glow.addColorStop(1, "rgba(0, 0, 0, 0)");
    } else {
      glow.addColorStop(0, `rgba(116, 198, 255, ${(0.36 * breath).toFixed(3)})`);
      glow.addColorStop(0.55, `rgba(155, 114, 242, ${(0.14 * breath).toFixed(3)})`);
      glow.addColorStop(1, "rgba(0, 0, 0, 0)");
    }
    ctx.fillStyle = glow;
    ctx.beginPath();
    ctx.arc(cx, cy, 26, 0, Math.PI * 2);
    ctx.fill();
  }

  for (let r = 0; r < rows.length; r++) {
    const line = rows[r] ?? "";
    const steamShift = kind === "coffee" && r < 2 ? (Math.floor(tick / 6) % 2 === 0 ? 0 : 1) : 0;
    for (let c = 0; c < line.length; c++) {
      const ch = line[c];
      if (!ch || ch === ".") continue;
      ctx.fillStyle = HABITAT_PAL[ch] ?? "#ffffff";
      ctx.fillRect(leftX + (c + steamShift) * PIXEL, topY + r * PIXEL, PIXEL, PIXEL);
    }
  }
}

export function drawMascot(
  ctx: CanvasRenderingContext2D,
  mascot: MascotState,
  tick: number,
  originX: number,
  baseY: number,
): void {
  const pal = PALETTE[mascot.id];
  const rows = selectSprite(mascot, tick);
  const workBob = mascot.mood === "working" ? (Math.floor(tick / 3) % 2 === 0 ? -3 : 0) : 0;
  const idleBob = mascot.mood === "idle" ? (Math.floor(tick / 14) % 2 === 0 ? 0 : -1) : 0;
  const topY = Math.round(baseY - MASCOT_H + mascot.jumpY + workBob + idleBob);
  const leftX = Math.round(originX);

  const cx = leftX + MASCOT_W / 2;
  const cy = topY + MASCOT_H * 0.56;
  const glow = ctx.createRadialGradient(cx, cy, 2, cx, cy, 32);
  glow.addColorStop(0, mascot.aurora ? "rgba(130, 198, 255, 0.34)" : pal.glow);
  glow.addColorStop(1, "rgba(0, 0, 0, 0)");
  ctx.fillStyle = glow;
  ctx.beginPath();
  ctx.arc(cx, cy, 32, 0, Math.PI * 2);
  ctx.fill();

  const shiftEye = mascot.mood === "idle" || mascot.mood === "working" ? mascot.lookX : 0;

  for (let r = 0; r < rows.length; r++) {
    const line = rows[r];
    if (!line) continue;
    for (let c = 0; c < line.length; c++) {
      const ch = line[c];
      if (ch === "." || ch === " ") continue;
      if (ch === "o") {
        // Fill body pixel underneath eye when eyes shift left/right to track pointer.
        if (shiftEye !== 0) {
          ctx.fillStyle = mascot.aurora ? auroraColor(c, r, tick) : pal.main;
          ctx.fillRect(leftX + c * PIXEL, topY + r * PIXEL, PIXEL, PIXEL);
        }
        continue;
      }
      if (ch === "s") {
        ctx.fillStyle = pal.shade;
      } else if (mascot.aurora) {
        ctx.fillStyle = auroraColor(c, r, tick);
      } else {
        ctx.fillStyle = (r + c) % 4 === 0 ? pal.lite : r === 8 ? pal.shade : pal.main;
      }
      ctx.fillRect(leftX + c * PIXEL, topY + r * PIXEL, PIXEL, PIXEL);
    }
  }

  // Draw eyes in a second pass so shifted eye columns always appear cleanly over body pixels.
  ctx.fillStyle = pal.eye;
  for (let r = 0; r < rows.length; r++) {
    const line = rows[r];
    if (!line) continue;
    for (let c = 0; c < line.length; c++) {
      if (line[c] === "o") {
        ctx.fillRect(leftX + (c + shiftEye) * PIXEL, topY + r * PIXEL, PIXEL, PIXEL);
      }
    }
  }

  if (mascot.stackedOn) {
    ctx.fillStyle = "#f2b84b";
    ctx.fillRect(leftX + 7 * PIXEL, topY - PIXEL, PIXEL * 2, PIXEL);
  }

  if (mascot.heartTimer > 0) {
    const lift = Math.round((12 - mascot.heartTimer) * 1.6);
    const hx = leftX + 5 * PIXEL;
    const hy = topY - 12 - lift;
    ctx.fillStyle = mascot.aurora ? "#74d4ff" : "#ff5c7c";
    const heart = [".#.#.", "#####", ".###.", "..#.."];
    for (let r = 0; r < heart.length; r++) {
      const row = heart[r] ?? "";
      for (let c = 0; c < row.length; c++) {
        if (row[c] === "#") ctx.fillRect(hx + c * 2, hy + r * 2, 2, 2);
      }
    }
  } else if (mascot.mood === "sleep") {
    const phase = Math.floor(tick / 7) % 3;
    ctx.fillStyle = "rgba(218, 228, 255, 0.56)";
    ctx.font = "600 9px var(--font-sans, sans-serif)";
    ctx.fillText(phase === 0 ? "z" : phase === 1 ? "zZ" : "zZz", leftX + MASCOT_W - 8, topY - 2);
  }
}
