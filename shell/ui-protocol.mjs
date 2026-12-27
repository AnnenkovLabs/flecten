import { readFile } from "node:fs/promises";
import { extname, join, normalize, sep } from "node:path";

const contentTypeByExtension = {
  ".css": "text/css; charset=utf-8",
  ".html": "text/html; charset=utf-8",
  ".ico": "image/x-icon",
  ".js": "text/javascript; charset=utf-8",
  ".json": "application/json; charset=utf-8",
  ".png": "image/png",
  ".svg": "image/svg+xml",
  ".ttf": "font/ttf",
  ".woff": "font/woff",
  ".woff2": "font/woff2",
};

/** Serves the built interface of `uiRoot` over `flecten://app`, and nothing outside of it. */
export function uiProtocol(uiRoot, migration) {
  return async (request) => {
    const pathname = decodeURIComponent(new URL(request.url).pathname);
    if (new URL(request.url).pathname === "/profile-migration") return migration(request);
    const filePath = normalize(join(uiRoot, pathname));
    if (filePath !== uiRoot && !filePath.startsWith(`${uiRoot}${sep}`)) {
      return new Response("Not found", { status: 404 });
    }
    try {
      const data = await readFile(filePath);
      const contentType = contentTypeByExtension[extname(filePath).toLowerCase()];
      return new Response(data, {
        headers: contentType ? { "content-type": contentType } : undefined,
      });
    } catch {
      return new Response("Not found", { status: 404 });
    }
  };
}
