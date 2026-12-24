import { svelte } from "@sveltejs/vite-plugin-svelte";
import { createServer, defineConfig, type Plugin } from "vite";

// The page of Flamewake lives in flamewake/ui. Built, it sits in ui/dist/flamewake/; in development it is served from
// this server under /flamewake/, so that Flecten and the page share one origin in both.
const flamewakePage = (): Plugin => ({
  name: "flamewake-page",
  apply: "serve",
  async configureServer(server) {
    const page = await createServer({
      configFile: "flamewake/ui/vite.config.ts",
      base: "/flamewake/",
      appType: "spa",
      server: {
        middlewareMode: true,
        hmr: server.httpServer ? { server: server.httpServer, path: "hmr" } : false,
      },
    });
    server.middlewares.use((request, response, next) =>
      request.url?.startsWith("/flamewake/") ? page.middlewares(request, response, next) : next(),
    );
    server.httpServer?.once("close", () => void page.close());
  },
});

export default defineConfig({
  root: "ui",
  base: "./",
  plugins: [svelte(), flamewakePage()],
  build: {
    outDir: "dist",
    emptyOutDir: true,
    target: "chrome130",
    // The MCP Apps bridge logs every message with console.debug.
    rolldownOptions: { treeshake: { manualPureFunctions: ["console.debug"] } },
  },
  server: {
    port: 5173,
    strictPort: true,
    watch: { ignored: ["**/.svelte-check/**"] },
  },
});
