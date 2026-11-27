import { readFile, realpath, stat } from "node:fs/promises";
import { createServer } from "node:http";
import { extname, isAbsolute, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { parseArgs } from "node:util";

const host = "127.0.0.1";
const output = fileURLToPath(new URL("../build/docs-site/", import.meta.url));
const contentTypes = {
  ".css": "text/css; charset=utf-8",
  ".html": "text/html; charset=utf-8",
  ".js": "text/javascript; charset=utf-8",
  ".png": "image/png",
  ".cpp": "text/plain; charset=utf-8",
  ".h": "text/plain; charset=utf-8",
  ".md": "text/plain; charset=utf-8",
  ".zen": "text/plain; charset=utf-8",
};

function isInside(root, file) {
  const path = relative(root, file);
  return path !== ".." && !path.startsWith(".." + sep) && !isAbsolute(path);
}

function reply(response, status, message) {
  response.writeHead(status, { "Content-Type": "text/plain; charset=utf-8" });
  response.end(message + "\n");
}

async function serve(root, request, response) {
  if (request.method !== "GET" && request.method !== "HEAD") {
    response.setHeader("Allow", "GET, HEAD");
    reply(response, 405, "Method not allowed");
    return;
  }

  let path;
  try {
    path = decodeURIComponent(request.url.split("?", 1)[0]);
  } catch {
    reply(response, 400, "Invalid URL");
    return;
  }
  if (!path.startsWith("/") || /[\\:\0]/.test(path)) {
    reply(response, 400, "Invalid URL");
    return;
  }

  const requested = resolve(root, "." + (path === "/" ? "/index.html" : path));
  if (!isInside(root, requested)) {
    reply(response, 404, "Page not found");
    return;
  }

  try {
    const file = await realpath(requested);
    if (!isInside(root, file) || !(await stat(file)).isFile()) {
      reply(response, 404, "Page not found");
      return;
    }
    const body = await readFile(file);
    response.writeHead(200, {
      "Content-Type": contentTypes[extname(file).toLowerCase()] ?? "application/octet-stream",
      "Content-Length": body.length,
      "Cache-Control": "no-cache",
    });
    response.end(request.method === "HEAD" ? undefined : body);
  } catch (error) {
    if (["ENOENT", "ENOTDIR", "EISDIR"].includes(error.code)) {
      reply(response, 404, "Page not found");
    } else {
      console.error(error.message);
      reply(response, 500, "Could not read the page");
    }
  }
}

async function main() {
  const { values } = parseArgs({
    options: {
      port: { type: "string", default: "8000" },
      help: { type: "boolean", short: "h" },
    },
  });
  if (values.help) {
    console.log("Usage: node scripts/serve_docs.mjs [--port 8000]");
    return;
  }

  const port = Number(values.port);
  if (!/^\d+$/.test(values.port) || port < 1 || port > 65535) {
    throw new Error("Pass a port number from 1 to 65535.");
  }

  const root = await realpath(output).catch(error => {
    if (error.code === "ENOENT") throw new Error("Docs build missing. Run npm run docs.");
    throw error;
  });
  const index = await stat(resolve(root, "index.html")).catch(error => {
    if (error.code === "ENOENT") return null;
    throw error;
  });
  if (!index?.isFile()) throw new Error("Docs build missing. Run npm run docs.");

  const server = createServer((request, response) => serve(root, request, response));
  server.on("error", error => {
    console.error(error.code === "EADDRINUSE" ? `Port ${port} is in use. Choose another with --port.` : error.message);
    process.exitCode = 1;
  });
  server.listen(port, host, () => console.log(`Zenith docs: http://${host}:${port}/ (Ctrl+C to stop)`));
}

main().catch(error => {
  console.error(error.message);
  process.exitCode = 1;
});
