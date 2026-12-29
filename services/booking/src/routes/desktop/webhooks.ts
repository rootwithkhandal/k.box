// Change feed, webhook management, and insights routes.

import { wallInstant } from "../../availability.ts";
import { hostKey, seal } from "../../crypto.ts";
import type { HostRow } from "../../db.ts";
import { isDev } from "../../env.ts";
import { invalid, json, notFound, readJson } from "../../http.ts";
import { randomId } from "../../ids.ts";
import { clientIp, pageLimit } from "../../ratelimit.ts";
import type { Route } from "../../router.ts";
import { addDays, daysBetween, wall } from "../../time.ts";
import * as v from "../../validate.ts";
import { isoTime } from "../../views.ts";
import { webhookAad, webhookSecret } from "../../webhooks.ts";
import { ID, pathParam } from "../common.ts";
import { noContent } from "./shared.ts";

export async function changes(r: Route, host: HostRow): Promise<Response> {
  const raw = r.url.searchParams.get("since");
  const since = raw === null || raw === "" ? 0 : v.int(Number(raw), "since", 0, Number.MAX_SAFE_INTEGER);
  const { results } = await r.env.DB.prepare("SELECT seq, type, booking_id, at FROM changes WHERE host_id = ? AND seq > ? ORDER BY seq LIMIT 500")
    .bind(host.id, since)
    .all<{ seq: number; type: string; booking_id: string | null; at: number }>();
  return json({
    changes: results.map((c) => ({ seq: c.seq, type: c.type, bookingId: c.booking_id, at: isoTime(c.at) })),
    seq: results.length ? results[results.length - 1].seq : since,
  });
}

interface WebhookRow {
  id: string;
  url: string;
  events: string;
  secret: string;
}

function webhookView(w: WebhookRow) {
  return { id: w.id, url: w.url, events: JSON.parse(w.events) as string[], secretConfigured: w.secret.length > 0 };
}

export async function listWebhooks(r: Route, host: HostRow): Promise<Response> {
  const { results } = await r.env.DB.prepare("SELECT id, url, events, secret FROM webhooks WHERE host_id = ? ORDER BY id").bind(host.id).all<WebhookRow>();
  return json({ webhooks: results.map(webhookView) });
}

async function findWebhook(r: Route, host: HostRow, id: string): Promise<WebhookRow | null> {
  return r.env.DB.prepare("SELECT id, url, events, secret FROM webhooks WHERE host_id = ? AND id = ?").bind(host.id, id).first<WebhookRow>();
}

export async function getWebhook(r: Route, host: HostRow): Promise<Response> {
  const w = await findWebhook(r, host, pathParam(r.params.id, ID));
  if (!w) throw notFound("This webhook does not exist.");
  return json(webhookView(w));
}

export async function putWebhook(r: Route, host: HostRow): Promise<Response> {
  await pageLimit(r.env, "webhook-put", `${host.id}:${clientIp(r.req)}`, r.now);
  const id = v.appId(r.params.id, "id");
  const input = v.webhook(await readJson(r.req), isDev(r.env));
  const old = await findWebhook(r, host, id);
  if (!old) {
    const count = await r.env.DB.prepare("SELECT count(*) AS n FROM webhooks WHERE host_id = ?").bind(host.id).first<{ n: number }>();
    if ((count?.n ?? 0) >= 10) throw invalid("id", "At most 10 webhooks.");
  }
  const secret = input.secret ?? (old ? await webhookSecret(r.env, host.id, id, old.secret) : randomId(24));
  const sealed = await seal(await hostKey(r.env.MASTER_KEY, host.id), secret, webhookAad(host.id, id));
  await r.env.DB.prepare(
    "INSERT INTO webhooks (host_id, id, url, events, secret) VALUES (?, ?, ?, ?, ?) ON CONFLICT (host_id, id) DO UPDATE SET url = excluded.url, events = excluded.events, secret = excluded.secret",
  )
    .bind(host.id, id, input.url, JSON.stringify(input.events), sealed)
    .run();
  return json({ id, url: input.url, events: input.events, secret });
}

export async function deleteWebhook(r: Route, host: HostRow): Promise<Response> {
  await pageLimit(r.env, "webhook-del", `${host.id}:${clientIp(r.req)}`, r.now);
  await r.env.DB.prepare("DELETE FROM webhooks WHERE host_id = ? AND id = ?").bind(host.id, pathParam(r.params.id, ID)).run();
  return noContent();
}

export async function insights(r: Route, host: HostRow): Promise<Response> {
  await pageLimit(r.env, "insights", `${host.id}:${clientIp(r.req)}`, r.now);
  const from = v.date(r.url.searchParams.get("from"), "from");
  const to = v.date(r.url.searchParams.get("to"), "to");
  if (to < from || daysBetween(from, to) > 366) throw invalid("to", "Ask for at most a year, ending after the start.");
  const { results } = await r.env.DB.prepare("SELECT event_type_id, start, status FROM bookings WHERE host_id = ? AND start >= ? AND start < ? LIMIT 50000")
    .bind(host.id, wallInstant(from, 0, host.timezone), wallInstant(addDays(to, 1), 0, host.timezone))
    .all<{ event_type_id: string; start: number; status: string }>();
  const byType = new Map<string, { booked: number; canceled: number }>();
  const byWeekday = new Array<number>(7).fill(0);
  const byHour = new Array<number>(24).fill(0);
  for (const b of results) {
    if (b.status === "declined") continue;
    const t = byType.get(b.event_type_id) ?? { booked: 0, canceled: 0 };
    t.booked++;
    if (b.status === "canceled") t.canceled++;
    byType.set(b.event_type_id, t);
    if (b.status === "canceled") continue;
    const w = wall(b.start, host.timezone);
    byWeekday[new Date(Date.UTC(w.y, w.m - 1, w.d)).getUTCDay()]++;
    byHour[Math.floor(w.minute / 60)]++;
  }
  return json({ byEventType: [...byType].map(([eventTypeId, t]) => ({ eventTypeId, ...t })), byWeekday, byHour });
}
