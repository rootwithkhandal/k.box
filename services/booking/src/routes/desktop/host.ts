// Host lifecycle routes: signup, slug checks, recovery, profile updates, and turn-off.

import { hostBySlug } from "../../db.ts";
import type { HostRow } from "../../db.ts";
import { send } from "../../email/guard.ts";
import { renderHostNotice } from "../../email/templates.ts";
import { HttpError, invalid, json, readJson } from "../../http.ts";
import { newApiKey, randomCode, randomId, randomSlug, sha256Hex } from "../../ids.ts";
import { clientIp, rateLimit } from "../../ratelimit.ts";
import type { Route } from "../../router.ts";
import * as v from "../../validate.ts";
import { hostUrl, hostView } from "../../views.ts";
import { locked } from "../common.ts";
import { isUnique, noContent, slugTaken } from "./shared.ts";

export async function signUp(r: Route): Promise<Response> {
  await rateLimit(r.env, "signup", clientIp(r.req), 3, 3600, r.now);
  // shortcut: desktop client has no Turnstile flow yet; add browser verification before enabling here.
  const input = v.hostCreate(await readJson(r.req));
  await rateLimit(r.env, "signup-email", await sha256Hex(input.email.toLowerCase()), 3, 86400, r.now);
  if (await hostBySlug(r.env.DB, input.slug)) throw slugTaken(r.env, input.slug);
  const existingEmail = await r.env.DB.prepare("SELECT 1 FROM hosts WHERE lower(email) = ?").bind(input.email.toLowerCase()).first();
  if (existingEmail) throw new HttpError(409, "email_taken", "An account with this email already exists.", "email");
  const id = randomId();
  const apiKey = newApiKey();
  try {
    await r.env.DB.prepare(
      "INSERT INTO hosts (id, slug, name, email, timezone, locale, api_key_hash, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
    )
      .bind(id, input.slug, input.name, input.email, input.timezone, input.locale, await sha256Hex(apiKey), r.now)
      .run();
  } catch (e) {
    if (isUnique(e)) {
      if (String(e).includes("hosts_email_unique") || String(e).includes("email")) {
        throw new HttpError(409, "email_taken", "An account with this email already exists.", "email");
      }
      throw slugTaken(r.env, input.slug);
    }
    throw e;
  }
  return json({ hostId: id, apiKey, url: hostUrl(r.env, input.slug) }, 201);
}

export async function slugCheck(r: Route): Promise<Response> {
  await rateLimit(r.env, "slug", clientIp(r.req), 60, 60, r.now);
  const raw = (r.url.searchParams.get("slug") ?? "").trim().toLowerCase().slice(0, 60);
  const valid = (s: string) => {
    try {
      v.hostSlug(s);
      return true;
    } catch {
      return false;
    }
  };
  const stem = raw.replace(/[^a-z0-9]+/g, "-").replace(/^-+|-+$/g, "").slice(0, 32) || "my";
  const candidates = [...new Set([stem, `${stem}-meet`, `${stem}-call`, ...[2, 3, 4, 5, 6, 7, 8, 9].map((n) => `${stem}${n}`), `${stem}-${randomSlug(3)}`])].filter(
    (s) => s !== raw && valid(s),
  );
  const asked = valid(raw) ? [raw] : [];
  const all = [...asked, ...candidates];
  const { results } = await r.env.DB.prepare(`SELECT slug FROM hosts WHERE slug IN (${all.map(() => "?").join(", ")})`)
    .bind(...all)
    .all<{ slug: string }>();
  const used = new Set(results.map((x) => x.slug));
  return json({ free: asked.length === 1 && !used.has(raw), suggestions: candidates.filter((s) => !used.has(s)).slice(0, 2) });
}

const recoveryHash = (email: string, code: string) => sha256Hex(`recovery:${email.toLowerCase()}:${code}`);

export async function recover(r: Route): Promise<Response> {
  await rateLimit(r.env, "recover", clientIp(r.req), 5, 3600, r.now);
  const email = v.email((await readJson(r.req)).email, "email").toLowerCase();
  await rateLimit(r.env, "recover-email", await sha256Hex(email), 3, 3600, r.now);
  const host = await r.env.DB.prepare("SELECT * FROM hosts WHERE lower(email) = ?").bind(email).first<HostRow>();
  if (host) {
    const code = randomCode();
    await r.env.DB.prepare(
      "INSERT INTO recovery (email, host_id, code_hash, expires_at, attempts) VALUES (?, ?, ?, ?, 0) ON CONFLICT (email) DO UPDATE SET host_id = excluded.host_id, code_hash = excluded.code_hash, expires_at = excluded.expires_at, attempts = 0",
    )
      .bind(email, host.id, await recoveryHash(email, code), r.now + 15 * 60_000)
      .run();
    // Sent after the answer: the time to answer says nothing about whether the address exists.
    r.exec.waitUntil(send(r.env, host, renderHostNotice("recovery", host, { code }), { template: "recovery", side: "host", bookingId: null, dedupe: null }, r.now));
  }
  return json({}, 202);
}

function constantTimeEqualHex(a: string, b: string): boolean {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return diff === 0;
}

export async function recoverConfirm(r: Route): Promise<Response> {
  await rateLimit(r.env, "recover-confirm", clientIp(r.req), 10, 3600, r.now);
  const body = await readJson(r.req);
  const email = v.email(body.email, "email").toLowerCase();
  await rateLimit(r.env, "recover-confirm-email", await sha256Hex(email), 5, 3600, r.now);
  const code = typeof body.code === "string" ? body.code.trim() : "";
  const refused = invalid("code", "This code is not valid. Ask for a new one.");
  if (!/^\d{6}$/.test(code)) throw refused;
  const row = await r.env.DB.prepare(
    "UPDATE recovery SET attempts = attempts + 1 WHERE email = ? AND attempts < 5 AND expires_at >= ? RETURNING host_id, code_hash",
  )
    .bind(email, r.now)
    .first<{ host_id: string; code_hash: string }>();
  if (!row) throw refused;
  if (!constantTimeEqualHex(await recoveryHash(email, code), row.code_hash)) throw refused;
  const apiKey = newApiKey();
  await r.env.DB.batch([
    r.env.DB.prepare("UPDATE hosts SET api_key_hash = ? WHERE id = ?").bind(await sha256Hex(apiKey), row.host_id),
    r.env.DB.prepare("DELETE FROM recovery WHERE email = ?").bind(email),
  ]);
  return json({ apiKey });
}

export async function patchHost(r: Route, host: HostRow): Promise<Response> {
  const p = v.hostPatch(await readJson(r.req));
  if (p.slug && p.slug !== host.slug && (await hostBySlug(r.env.DB, p.slug))) throw slugTaken(r.env, p.slug);
  const columns: [string, unknown][] = [];
  if (p.slug !== undefined) columns.push(["slug", p.slug]);
  if (p.name !== undefined) columns.push(["name", p.name]);
  if (p.welcome !== undefined) columns.push(["welcome", p.welcome]);
  if (p.avatarUrl !== undefined) columns.push(["avatar_url", p.avatarUrl]);
  if (p.timezone !== undefined) columns.push(["timezone", p.timezone]);
  if (p.email !== undefined) columns.push(["email", p.email.toLowerCase()]);
  if (p.brandColor !== undefined) columns.push(["brand_color", p.brandColor]);
  if (p.notifyEmail !== undefined) columns.push(["notify_email", p.notifyEmail ? 1 : 0]);
  if (columns.length) {
    try {
      const statements = [
        r.env.DB.prepare(`UPDATE hosts SET ${columns.map(([k]) => `${k} = ?`).join(", ")} WHERE id = ?`).bind(
          ...columns.map(([, x]) => x),
          host.id,
        ),
      ];
      if (p.email !== undefined) {
        statements.push(r.env.DB.prepare("DELETE FROM recovery WHERE host_id = ?").bind(host.id));
      }
      await r.env.DB.batch(statements);
    } catch (e) {
      if (isUnique(e)) {
        if (p.email && (String(e).includes("hosts_email_unique") || String(e).includes("email"))) {
          throw new HttpError(409, "email_taken", "An account with this email already exists.", "email");
        }
        if (p.slug) throw slugTaken(r.env, p.slug);
      }
      throw e;
    }
  }
  const updated = await r.env.DB.prepare("SELECT * FROM hosts WHERE id = ?").bind(host.id).first<HostRow>();
  return json(hostView(r.env, updated as HostRow));
}

/**
 * Turn off: every row of the host goes, credentials first. Calendar events stay in the calendars.
 * The mail log stays until the cron removes it (30 days, hashed addresses only): a new host must
 * not reset the caps of the address it mailed.
 */
export async function turnOff(r: Route, host: HostRow): Promise<Response> {
  await locked(r, host.id, { op: "turnOff" });
  return noContent();
}
