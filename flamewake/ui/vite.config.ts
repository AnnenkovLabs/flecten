import { fileURLToPath } from "node:url";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

// The page may load only itself and its own data: and blob: pictures and fonts. distortion-waves draws the room into an
// SVG picture (data:) and fetches the fonts and pictures the room uses to put them into it (data: and blob:); nothing else.
const SECURITY = "default-src 'none'; script-src 'self'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data: blob:; connect-src 'self' data: blob:; base-uri 'none'; form-action 'none'";

// The page is served from the same origin as Flecten, under flamewake/, with relative paths: one JS, one CSS, the font inlined into the CSS.
export default defineConfig(({ command, mode }) => ({
  root: fileURLToPath(new URL(".", import.meta.url)),
  base: "./",
  // Next to the optimised packages of Flecten itself, not on top of them: both servers run in one process in development.
  cacheDir: fileURLToPath(new URL("../../node_modules/.vite-flamewake", import.meta.url)),
  plugins: [
    react(),
    // The dev server needs its own scripts, so only the built page carries the policy.
    { name: "flamewake-security", apply: "build", transformIndexHtml: () => [{ tag: "meta", attrs: { "http-equiv": "Content-Security-Policy", content: SECURITY }, injectTo: "head-prepend" }] },
  ],
  define: { __DEMO__: JSON.stringify(command === "serve" || mode === "demo") },
  build: {
    target: "safari15",
    outDir: "../../ui/dist/flamewake",
    emptyOutDir: true,
    cssCodeSplit: false,
    assetsInlineLimit: 1_000_000,
    chunkSizeWarningLimit: 2000,
    rollupOptions: { output: { codeSplitting: false, entryFileNames: "assets/app.js", assetFileNames: "assets/app[extname]" } },
  },
}));
