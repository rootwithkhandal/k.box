// Shared helpers for desktop API route modules.

import type { HostRow } from "../../db.ts";
import type { Env } from "../../env.ts";
import { HttpError, unauthorized } from "../../http.ts";
import { sha256Hex } from "../../ids.ts";
import { clientIp, pageLimit } from "../../ratelimit.ts";
import type { Route } from "../../router.ts";

export type Authed = (r: Route, host: HostRow) => Promise<Response>;

const API_KEY = /^hb_[A-Za-z0-9_-]{43}$/;

export function auth(handler: Authed) {
  return async (r: Route) => {
    const ip = clientIp(r.req);
    const m = /^Bearer (\S+)$/.exec(r.req.headers.get("authorization") ?? "");
    if (!m || !API_KEY.test(m[1])) {
      await pageLimit(r.env, "auth-bad", ip, r.now);
      throw unauthorized();
    }
    await pageLimit(r.env, "auth", ip, r.now);
    const host = await r.env.DB.prepare("SELECT * FROM hosts WHERE api_key_hash = ?").bind(await sha256Hex(m[1])).first<HostRow>();
    if (!host) {
      await pageLimit(r.env, "auth-bad", ip, r.now);
      throw unauthorized();
    }
    return handler(r, host);
  };
}

export const isUnique = (e: unknown) => String(e).includes("UNIQUE constraint failed");

export function slugTaken(env: Env, slug: string): HttpError {
  return new HttpError(409, "slug_taken", `${new URL(env.PUBLIC_URL).host}/${slug} is taken.`, "slug");
}

export const noContent = () => new Response(null, { status: 204 });
