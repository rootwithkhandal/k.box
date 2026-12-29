// Schedule and event type routes (including single-use and one-off links).

import { eventTypeById, scheduleById, toEventType, toSchedule } from "../../db.ts";
import type { EventTypeRow, HostRow, ScheduleRow, StoredEventType } from "../../db.ts";
import { isDev } from "../../env.ts";
import { HttpError, invalid, json, notFound, readJson } from "../../http.ts";
import { randomId, randomSlug } from "../../ids.ts";
import type { EventType } from "../../model.ts";
import { clientIp, pageLimit } from "../../ratelimit.ts";
import type { Route } from "../../router.ts";
import * as v from "../../validate.ts";
import { eventTypeView, singleUrl } from "../../views.ts";
import { ID, pathParam } from "../common.ts";
import { isUnique, noContent } from "./shared.ts";

export async function listSchedules(r: Route, host: HostRow): Promise<Response> {
  const { results } = await r.env.DB.prepare("SELECT * FROM schedules WHERE host_id = ? ORDER BY name").bind(host.id).all<ScheduleRow>();
  return json({ schedules: results.map(toSchedule) });
}

export async function putSchedule(r: Route, host: HostRow): Promise<Response> {
  const s = v.schedule(await readJson(r.req), v.appId(r.params.id, "id"));
  await r.env.DB.prepare(
    "INSERT INTO schedules (host_id, id, name, timezone, weekly, overrides) VALUES (?, ?, ?, ?, ?, ?) ON CONFLICT (host_id, id) DO UPDATE SET name = excluded.name, timezone = excluded.timezone, weekly = excluded.weekly, overrides = excluded.overrides",
  )
    .bind(host.id, s.id, s.name, s.timezone, JSON.stringify(s.weekly), JSON.stringify(s.overrides))
    .run();
  return json(s);
}

export async function deleteSchedule(r: Route, host: HostRow): Promise<Response> {
  const id = pathParam(r.params.id, ID);
  const used = await r.env.DB.prepare("SELECT 1 FROM event_types WHERE host_id = ? AND deleted = 0 AND json_extract(config, '$.scheduleId') = ? LIMIT 1")
    .bind(host.id, id)
    .first();
  if (used) throw new HttpError(409, "in_use", "An event type uses this schedule.");
  await r.env.DB.prepare("DELETE FROM schedules WHERE host_id = ? AND id = ?").bind(host.id, id).run();
  return noContent();
}

export async function liveEventType(r: Route, host: HostRow): Promise<StoredEventType> {
  const et = await eventTypeById(r.env.DB, host.id, pathParam(r.params.id, ID));
  if (!et || et.deleted) throw notFound("This event type does not exist.");
  return et;
}

export async function listEventTypes(r: Route, host: HostRow): Promise<Response> {
  const { results } = await r.env.DB.prepare("SELECT * FROM event_types WHERE host_id = ? AND deleted = 0 ORDER BY position, title").bind(host.id).all<EventTypeRow>();
  return json({ eventTypes: results.map((row) => eventTypeView(r.env, host, toEventType(row))) });
}

async function saveEventType(r: Route, host: HostRow, et: EventType): Promise<void> {
  if (!et.config.fixedSlots && !(await scheduleById(r.env.DB, host.id, et.config.scheduleId))) throw invalid("config.scheduleId", "This schedule does not exist.");
  const clash = await r.env.DB.prepare("SELECT 1 FROM event_types WHERE host_id = ? AND slug = ? AND deleted = 0 AND id != ?").bind(host.id, et.slug, et.id).first();
  const taken = new HttpError(409, "slug_taken", `The link ${et.slug} is taken.`, "slug");
  if (clash) throw taken;
  try {
    await r.env.DB.prepare(
      `INSERT INTO event_types (host_id, id, slug, title, description, secret, active, kind, config, position, deleted) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 0)
       ON CONFLICT (host_id, id) DO UPDATE SET slug = excluded.slug, title = excluded.title, description = excluded.description, secret = excluded.secret,
       active = excluded.active, kind = excluded.kind, config = excluded.config, position = excluded.position, deleted = 0`,
    )
      .bind(host.id, et.id, et.slug, et.title, et.description, et.secret ? 1 : 0, et.active ? 1 : 0, et.kind, JSON.stringify(et.config), et.position)
      .run();
  } catch (e) {
    if (isUnique(e)) throw taken;
    throw e;
  }
}

export async function putEventType(r: Route, host: HostRow): Promise<Response> {
  const et = v.eventType(await readJson(r.req, 256 * 1024), v.appId(r.params.id, "id"), isDev(r.env));
  await saveEventType(r, host, et);
  return json(eventTypeView(r.env, host, { ...et, deleted: false }));
}

export async function deleteEventType(r: Route, host: HostRow): Promise<Response> {
  await r.env.DB.prepare("UPDATE event_types SET deleted = 1, active = 0 WHERE host_id = ? AND id = ?").bind(host.id, pathParam(r.params.id, ID)).run();
  return noContent();
}

export async function singleUse(r: Route, host: HostRow): Promise<Response> {
  await pageLimit(r.env, "single-use", `${host.id}:${clientIp(r.req)}`, r.now);
  const et = await liveEventType(r, host);
  const token = randomId(18);
  await r.env.DB.prepare("INSERT INTO single_use (token, host_id, event_type_id, created_at) VALUES (?, ?, ?, ?)").bind(token, host.id, et.id, r.now).run();
  return json({ url: singleUrl(r.env, token) }, 201);
}

export async function oneOff(r: Route, host: HostRow): Promise<Response> {
  await pageLimit(r.env, "one-off", `${host.id}:${clientIp(r.req)}`, r.now);
  const input = v.oneOff(await readJson(r.req), isDev(r.env));
  const config = v.eventConfig(
    { durations: [input.duration], locations: [input.location], fixedSlots: input.slots, minNotice: 0, allowInviteeReschedule: false },
    isDev(r.env),
  );
  const et: EventType = {
    id: `one-off-${randomId(12)}`,
    slug: `meet-${randomSlug(10)}`,
    title: input.title,
    description: input.description,
    secret: true,
    active: true,
    kind: "one_off",
    config,
    position: 0,
  };
  await saveEventType(r, host, et);
  const view = eventTypeView(r.env, host, { ...et, deleted: false });
  return json({ eventType: view, url: view.url }, 201);
}
