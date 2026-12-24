import { appendFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";

const here = (path: string) => fileURLToPath(new URL(path, import.meta.url));
const daemon = { target: "http://127.0.0.1:4318", ws: true };

// Served by Flecten's remote listener under /vr/. In development localhost through `adb reverse` is a secure context.
export default defineConfig(({ command }) => ({
  root: here("."),
  base: "./",
  cacheDir: here("../node_modules/.vite-vr"),
  server: { port: Number(process.env.VR_PORT ?? 5190), strictPort: true, proxy: { "/api": daemon } },
  worker: { format: "es" as const },
  build: {
    outDir: here("../ui/dist/vr"),
    emptyOutDir: true,
    target: "chrome130",
    chunkSizeWarningLimit: 5000,
    rollupOptions: { input: command === "build" ? [here("index.html"), here("share.html")] : [] },
  },
  plugins: [
    {
      name: "stats",
      configureServer(server) {
        server.middlewares.use("/stats", (request, response) => {
          let body = "";
          request.on("data", (chunk) => (body += chunk));
          request.on("end", async () => {
            await appendFile(here("stats.jsonl"), `${body}\n`);
            response.end();
          });
        });
      },
    },
  ],
}));
