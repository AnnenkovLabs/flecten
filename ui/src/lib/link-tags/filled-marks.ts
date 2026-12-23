import type { LinkMark } from "./marks";

/** The filled style: a solid badge in the colour of the service or file type with a white sign. */

const image = (body: string, box = "0 0 24 24") =>
  `<svg xmlns="http://www.w3.org/2000/svg" viewBox="${box}">${body}</svg>`;

const badge = (color: string, sign: string) =>
  image(`<rect x="1" y="1" width="22" height="22" rx="5.5" fill="${color}"/>${sign}`);

const word = (color: string, text: string, size: number, ink = "#fff") =>
  badge(
    color,
    `<text x="12" y="${12 + size * 0.36}" text-anchor="middle" font-family="Arial,Helvetica,sans-serif" font-weight="700" font-size="${size}" fill="${ink}">${text}</text>`,
  );

const page = (color: string, fold: string) =>
  image(
    `<path d="M4 4a3 3 0 0 1 3-3h7l6 6v13a3 3 0 0 1-3 3H7a3 3 0 0 1-3-3z" fill="${color}"/><path d="M14 1l6 6h-4a2 2 0 0 1-2-2z" fill="${fold}"/><path d="M7.5 12h9M7.5 15.5h9M7.5 19h5" stroke="#fff" stroke-width="1.8" stroke-linecap="round"/>`,
  );

const turned = (angles: number[], shape: (turn: string) => string) =>
  angles.map((angle) => shape(`transform="rotate(${angle} 12 12)"`)).join("");

const DRAWN = {
  file: page("#7f8794", "#c3c8d0"),
  markdown: page("#22a559", "#93e0b1"),
  folder: image(
    '<path d="M1 6a3 3 0 0 1 3-3h4.6a3 3 0 0 1 2.1.9L12.8 6H20a3 3 0 0 1 3 3v2H1z" fill="#d99a26"/><path d="M1 9.5h22V18a3 3 0 0 1-3 3H4a3 3 0 0 1-3-3z" fill="#f2b84b"/>',
  ),
  typescript: word("#3178c6", "TS", 12),
  javascript: word("#f0db4f", "JS", 12, "#323330"),
  css: word("#7a45c9", "CSS", 9),
  html: word("#e34f26", "&lt;/&gt;", 10),
  php: word("#6a70b5", "PHP", 9),
  cpp: word("#1572b6", "C++", 9.5),
  sql: word("#a03fb8", "SQL", 9),
  json: word("#d47628", "{ }", 12),
  react: badge(
    "#0f86b3",
    `<g fill="none" stroke="#fff" stroke-width="1.7">${turned([0, 60, 120], (turn) => `<ellipse cx="12" cy="12" rx="8.6" ry="3.4" ${turn}/>`)}</g><circle cx="12" cy="12" r="2" fill="#fff"/>`,
  ),
  yaml: badge(
    "#d9363e",
    '<path d="M8 8.5v5a2 2 0 0 0 2 2h4" fill="none" stroke="#fff" stroke-width="1.8"/><rect x="4.5" y="5" width="7.5" height="5" rx="1.4" fill="#fff"/><rect x="12.5" y="13" width="7.5" height="5" rx="1.4" fill="#fff"/>',
  ),
  settings: image(
    `<defs><mask id="m"><rect width="24" height="24" fill="#fff"/><circle cx="12" cy="12" r="3.3"/></mask></defs><g fill="#e5a62f" mask="url(#m)">${turned([0, 45, 90, 135, 180, 225, 270, 315], (turn) => `<rect x="9.7" y="1" width="4.6" height="6" rx="1.4" ${turn}/>`)}<circle cx="12" cy="12" r="8"/></g>`,
  ),
  web: image(
    '<circle cx="12" cy="12" r="11" fill="#2f8df5"/><g fill="none" stroke="#fff" stroke-width="1.6"><ellipse cx="12" cy="12" rx="4.6" ry="10.2"/><path d="M2 8.6h20M2 15.4h20"/></g>',
  ),
  linear: image(
    '<path fill="#7f88f0" d="M2.886 4.18A11.982 11.982 0 0 1 11.99 0C18.624 0 24 5.376 24 12.009c0 3.64-1.62 6.903-4.18 9.105L2.887 4.18ZM1.817 5.626l16.556 16.556c-.524.33-1.075.62-1.65.866L.951 7.277c.247-.575.537-1.126.866-1.65ZM.322 9.163l14.515 14.515c-.71.172-1.443.282-2.195.322L0 11.358a12 12 0 0 1 .322-2.195Zm-.17 4.862 9.823 9.824a12.02 12.02 0 0 1-9.824-9.824Z"/>',
    "-1 -1 26 26",
  ),
  huggingface: image(
    '<circle cx="12" cy="11.5" r="10.5" fill="#ffd21e"/><g fill="#3a3b45"><circle cx="8.2" cy="9.6" r="1.6"/><circle cx="15.8" cy="9.6" r="1.6"/></g><path d="M7 13.4h10a5 4.8 0 0 1-10 0z" fill="#e8483b"/><g fill="#ff9d0b"><circle cx="4.6" cy="19" r="3.2"/><circle cx="19.4" cy="19" r="3.2"/></g>',
  ),
} satisfies Partial<Record<LinkMark, string>>;

/** Solid black or white logos: they take the colour of the text, so they fit any theme. */
export const INK_MARKS = ["github", "vercel"] as const;

type Drawn = keyof typeof DRAWN | (typeof INK_MARKS)[number];

/** Every other mark is its own sign in white on this colour. */
const COLORS: Readonly<Record<Exclude<LinkMark, Drawn>, string>> = {
  behance: "#1769ff",
  bluesky: "#1185fe",
  board: "#e0568a",
  book: "#2f9e6e",
  bug: "#d9363e",
  calendar: "#3b7ded",
  claude: "#d97757",
  codepen: "#47494e",
  container: "#1d8fe0",
  discord: "#5865f2",
  dribbble: "#ea4c89",
  dropbox: "#0061ff",
  figma: "#a259ff",
  framer: "#0a7cff",
  gemini: "#4c7df0",
  git: "#e8553a",
  gitlab: "#e2602c",
  google: "#4285f4",
  "google-doc": "#3f7ee8",
  "google-drive": "#1e9e57",
  "google-sheet": "#1a9a5a",
  instagram: "#d6307a",
  linkedin: "#0a66c2",
  local: "#3f8f5f",
  loom: "#625df5",
  mail: "#3b7ded",
  maps: "#2b9d4e",
  mastodon: "#6364ff",
  medium: "#4a4d52",
  news: "#e66a1f",
  notion: "#55585d",
  npm: "#cb3837",
  openai: "#10a37f",
  package: "#b9772f",
  paper: "#b4413c",
  pinterest: "#d8142b",
  python: "#3776ab",
  question: "#e08a1e",
  reddit: "#ff4500",
  slack: "#8a3a8c",
  spotify: "#1aa34a",
  teams: "#5b5fc7",
  telegram: "#229ed9",
  threads: "#4a4d52",
  ticket: "#2f76e0",
  tiktok: "#e0325c",
  trello: "#0b6fd6",
  twitch: "#9146ff",
  video: "#a23bd0",
  vimeo: "#1595c9",
  wikipedia: "#6b7078",
  x: "#4a4d52",
  youtube: "#e62117",
  zoom: "#2d8cff",
  image: "#d6447f",
  quote: "#8b6fe0",
  symbol: "#d08a24",
  chat: "#2f9e8f",
  pull: "#2ea04f",
  server: "#1797a6",
  command: "#d1568f",
  panel: "#d08a24",
  code: "#64748b",
  java: "#d9622b",
};

const isDrawn = (mark: LinkMark): mark is keyof typeof DRAWN => Object.hasOwn(DRAWN, mark);

/** The filled picture of a mark; `sign` is its outline drawn in the current colour. */
export function filledMark(mark: Exclude<LinkMark, (typeof INK_MARKS)[number]>, sign: string) {
  if (isDrawn(mark)) return DRAWN[mark];
  return badge(
    COLORS[mark],
    `<g transform="translate(4 4) scale(.667)" fill="none" color="#fff">${sign}</g>`,
  );
}
