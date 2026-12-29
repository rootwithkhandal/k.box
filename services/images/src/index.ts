// The image host behind r2.k.box: k.box uploads the logos and link icons of
// signatures, so every mail program can show them. Images are public and never change: the name is
// the SHA-256 of the bytes. README.md has the API.

import { sniff } from "./image.ts";

export interface Env {
  IMAGES: R2Bucket;
  /** Uploads for each install key: 20 a minute. */
  KEY_LIMIT?: RateLimit;
  /** Uploads for each client address: 40 a minute. */
  IP_LIMIT?: RateLimit;
  /** Reads for each client address: 120 a minute. */
  READ_LIMIT?: RateLimit;
  /** Optional HMAC secret for server-issued upload tokens (`hbi_<id>.<hex-sig>`). */
  UPLOAD_SIGNING_SECRET?: string;
  /** Deployment environment name; unsigned keys are refused when set to `"production"`. */
  ENV?: string;
  /** Dev/test opt-in only: allow unsigned `hbi_<43 chars>` bearer tokens. */
  ALLOW_UNSIGNED_KEYS?: string;
  PUBLIC_URL: string;
}

/** The largest upload: a logo or an icon for mail is far smaller. */
export const MAX_BYTES = 1024 * 1024;

// A key that the app makes on first use and keeps in the keyring: "hbi_" and 32 random bytes,
// base64url. It is not a secret from the person; it lets the host limit and find one install.
const PATH = /^\/i\/([0-9a-f]{64})\.(png|jpg|gif)$/;

export default {
  async fetch(req: Request, env: Env): Promise<Response> {
    const url = new URL(req.url);
    try {
      if (url.pathname === "/i" && req.method === "POST") return await upload(req, env);
      const m = PATH.exec(url.pathname);
      if (m && (req.method === "GET" || req.method === "HEAD")) return await serve(req, env, `i/${m[1]}.${m[2]}`);
      return error(404, "not_found");
    } catch (e) {
      console.error("images:", e instanceof Error ? e.message : String(e));
      return error(500, "failed");
    }
  },
};

async function readBounded(body: ReadableStream<Uint8Array> | null, limit: number): Promise<Uint8Array | null> {
  if (!body) return new Uint8Array();
  const reader = body.getReader();
  const chunks: Uint8Array[] = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > limit) {
      await reader.cancel();
      return null;
    }
    chunks.push(value);
  }
  const out = new Uint8Array(total);
  let offset = 0;
  for (const chunk of chunks) {
    out.set(chunk, offset);
    offset += chunk.byteLength;
  }
  return out;
}

async function verifySignedToken(header: string, secret: string): Promise<string | null> {
  const m = /^Bearer (hbi_[A-Za-z0-9_-]{16,64})\.([0-9a-f]{64})$/.exec(header);
  if (!m) return null;
  const enc = new TextEncoder();
  const key = await crypto.subtle.importKey("raw", enc.encode(secret), { name: "HMAC", hash: "SHA-256" }, false, ["verify"]);
  const sig = new Uint8Array(m[2].match(/.{2}/g)!.map((h) => parseInt(h, 16)));
  const ok = await crypto.subtle.verify("HMAC", key, sig, enc.encode(m[1]));
  return ok ? m[1] : null;
}

async function upload(req: Request, env: Env): Promise<Response> {
  const auth = req.headers.get("authorization") ?? "";
  let key: string | null = null;
  if (env.UPLOAD_SIGNING_SECRET) {
    key = await verifySignedToken(auth, env.UPLOAD_SIGNING_SECRET);
  } else if (env.ALLOW_UNSIGNED_KEYS === "true" && env.ENV !== "production") {
    const m = /^Bearer (hbi_[A-Za-z0-9_-]{43})$/.exec(auth);
    key = m ? m[1] : null;
  } else {
    return error(503, "upload_auth_unconfigured");
  }
  if (!key) return error(401, "bad_key");
  const keyHash = await sha256Hex(new TextEncoder().encode(key));
  if (env.KEY_LIMIT && !(await env.KEY_LIMIT.limit({ key: keyHash })).success) return error(429, "rate_limited");
  const ip = req.headers.get("cf-connecting-ip") ?? "unknown";
  if (env.IP_LIMIT && !(await env.IP_LIMIT.limit({ key: ip })).success) return error(429, "rate_limited");

  const declared = Number(req.headers.get("content-length") ?? "0");
  if (declared > MAX_BYTES) return error(413, "too_large");
  const bytes = await readBounded(req.body, MAX_BYTES);
  if (bytes === null) return error(413, "too_large");
  if (bytes.length === 0) return error(400, "empty");
  const format = sniff(bytes);
  if (!format) return error(415, "bad_image");

  const name = `i/${await sha256Hex(bytes)}.${format.ext}`;
  // The same bytes give the same name: a second upload writes nothing.
  if (!(await env.IMAGES.head(name))) {
    await env.IMAGES.put(name, bytes, {
      httpMetadata: { contentType: format.type, cacheControl: "public, max-age=31536000, immutable" },
      // Which install uploaded it (a hash of its key), for a report of abuse.
      customMetadata: { by: keyHash.slice(0, 32) },
    });
  }
  return json(201, { url: `${env.PUBLIC_URL}/${name}`, width: format.width, height: format.height, bytes: bytes.length });
}

async function serve(req: Request, env: Env, name: string): Promise<Response> {
  const ip = req.headers.get("cf-connecting-ip") ?? "unknown";
  if (env.READ_LIMIT && !(await env.READ_LIMIT.limit({ key: ip })).success) return error(429, "rate_limited");
  const etag = `"${name.slice(2, 66)}"`;
  const headers = new Headers({
    "cache-control": "public, max-age=31536000, immutable",
    etag,
    "x-content-type-options": "nosniff",
    // An image opened on its own runs nothing and loads nothing.
    "content-security-policy": "default-src 'none'; sandbox",
    "cross-origin-resource-policy": "cross-origin",
  });
  if (req.headers.get("if-none-match") === etag) return new Response(null, { status: 304, headers });
  const obj = req.method === "HEAD" ? await env.IMAGES.head(name) : await env.IMAGES.get(name);
  if (!obj) return error(404, "not_found");
  headers.set("content-type", obj.httpMetadata?.contentType ?? "application/octet-stream");
  headers.set("content-length", String(obj.size));
  return new Response(req.method === "HEAD" ? null : (obj as R2ObjectBody).body, { status: 200, headers });
}

async function sha256Hex(b: Uint8Array): Promise<string> {
  const d = new Uint8Array(await crypto.subtle.digest("SHA-256", b));
  return Array.from(d, (x) => x.toString(16).padStart(2, "0")).join("");
}

function json(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status, headers: { "content-type": "application/json", "cache-control": "no-store" } });
}

function error(status: number, code: string): Response {
  return json(status, { error: code });
}
