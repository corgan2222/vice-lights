// Shows the demo page on this computer, as GitHub Pages does: node serve.mjs [port]. Films need answers in parts.
import { createServer } from "node:http"
import { createReadStream, statSync } from "node:fs"
import { extname, join, normalize } from "node:path"
import { fileURLToPath } from "node:url"

const root = fileURLToPath(new URL("../../demo/page/", import.meta.url))
const kinds = { ".html": "text/html; charset=utf-8", ".json": "application/json", ".wasm": "application/wasm", ".jpg": "image/jpeg", ".png": "image/png", ".webp": "image/webp", ".mp4": "video/mp4", ".m4a": "audio/mp4", ".woff": "font/woff", ".svg": "image/svg+xml" }
createServer((request, answer) => {
  const path = normalize(decodeURIComponent(new URL(request.url, "http://x").pathname)).replace(/[\\/]$/, "/index.html")
  const file = join(root, path)
  let size
  try { size = statSync(file).size } catch { return answer.writeHead(404).end() }
  const [, from, to] = /bytes=(\d+)-(\d*)/.exec(request.headers.range ?? "") ?? []
  const part = from !== undefined, start = Number(from ?? 0), end = to ? Number(to) : size - 1
  answer.writeHead(part ? 206 : 200, { "Content-Type": kinds[extname(file)] ?? "application/octet-stream", "Content-Length": end - start + 1, "Accept-Ranges": "bytes", "Cache-Control": "no-store", ...(part && { "Content-Range": `bytes ${start}-${end}/${size}` }) })
  createReadStream(file, { start, end }).pipe(answer)
}).listen(Number(process.argv[2] ?? 8123), "127.0.0.1")
