// Booking listing, export, and mutation routes.

import { csv } from "../../csv.ts";
import { bookingById, eventTypeById, toBooking, toEventType } from "../../db.ts";
import type { BookingRow, EventTypeRow, HostRow, StoredBooking, StoredEventType } from "../../db.ts";
import type { Env } from "../../env.ts";
import { HttpError, invalid, json, notFound, readJson } from "../../http.ts";
import { base64url, fromBase64url } from "../../ids.ts";
import { notifyJob } from "../../jobs.ts";
import { clientIp, pageLimit } from "../../ratelimit.ts";
import type { Route } from "../../router.ts";
import { DAY } from "../../time.ts";
import * as v from "../../validate.ts";
import { bookingHostView, isoTime } from "../../views.ts";
import { flushJobs, ID, locked, pathParam } from "../common.ts";

const VIEWS = {
  upcoming: { where: "status = 'confirmed' AND end >= ?", now: true, asc: true },
  past: { where: "status = 'confirmed' AND end < ?", now: true, asc: false },
  canceled: { where: "status IN ('canceled', 'declined')", now: false, asc: false },
  pending: { where: "status = 'pending'", now: false, asc: true },
} as const;

async function eventTypesOf(env: Env, host: HostRow): Promise<Map<string, StoredEventType>> {
  const { results } = await env.DB.prepare("SELECT * FROM event_types WHERE host_id = ?").bind(host.id).all<EventTypeRow>();
  return new Map(results.map((row) => [row.id, toEventType(row)]));
}

/** The filtered bookings, oldest or newest first; `after` continues a page. */
async function findBookings(r: Route, host: HostRow, limit: number, after: [number, string] | null): Promise<StoredBooking[]> {
  const name = r.url.searchParams.get("view") ?? "upcoming";
  if (!Object.hasOwn(VIEWS, name)) throw invalid("view", "Use upcoming, past, canceled or pending.");
  const view = VIEWS[name as keyof typeof VIEWS];
  const where = ["host_id = ?", view.where];
  const args: unknown[] = [host.id];
  if (view.now) args.push(r.now);
  const et = r.url.searchParams.get("eventType");
  if (et) {
    where.push("event_type_id = ?");
    args.push(et.slice(0, 128));
  }
  const q = (r.url.searchParams.get("q") ?? "").trim().slice(0, 100);
  if (q) {
    const like = `%${q.toLowerCase().replace(/[\\%_]/g, (ch) => `\\${ch}`)}%`;
    where.push("(lower(name) LIKE ? ESCAPE '\\' OR lower(email) LIKE ? ESCAPE '\\')");
    args.push(like, like);
  }
  if (after) {
    where.push(view.asc ? "(start > ? OR (start = ? AND id > ?))" : "(start < ? OR (start = ? AND id < ?))");
    args.push(after[0], after[0], after[1]);
  }
  const dir = view.asc ? "ASC" : "DESC";
  const { results } = await r.env.DB.prepare(`SELECT * FROM bookings WHERE ${where.join(" AND ")} ORDER BY start ${dir}, id ${dir} LIMIT ?`)
    .bind(...args, limit)
    .all<BookingRow>();
  return results.map(toBooking);
}

function cursorOf(s: string | null): [number, string] | null {
  if (!s) return null;
  try {
    const value = JSON.parse(new TextDecoder().decode(fromBase64url(s)));
    if (Array.isArray(value) && Number.isInteger(value[0]) && typeof value[1] === "string") return [value[0], value[1]];
  } catch {
    // falls through to the error below
  }
  throw invalid("cursor", "This page link is not valid.");
}

export async function listBookings(r: Route, host: HostRow): Promise<Response> {
  const page = await findBookings(r, host, 51, cursorOf(r.url.searchParams.get("cursor")));
  const types = await eventTypesOf(r.env, host);
  const shown = page.slice(0, 50);
  const last = shown[shown.length - 1];
  return json({
    bookings: shown.flatMap((b) => {
      const et = types.get(b.eventTypeId);
      return et ? [bookingHostView(r.env, host, et, b, r.now)] : [];
    }),
    cursor: page.length > 50 && last ? base64url(new TextEncoder().encode(JSON.stringify([last.start, last.id]))) : null,
  });
}

export async function bookingsCsv(r: Route, host: HostRow): Promise<Response> {
  await pageLimit(r.env, "csv", `${host.id}:${clientIp(r.req)}`, r.now);
  const types = await eventTypesOf(r.env, host);
  const rows = (await findBookings(r, host, 10_000, null)).map((b) => {
    const et = types.get(b.eventTypeId);
    const answers = (et?.config.questions ?? [])
      .filter((q) => b.answers[q.id] !== undefined)
      .map((q) => `${q.label}: ${([] as string[]).concat(b.answers[q.id]).join(", ")}`)
      .join("; ");
    return [b.id, b.status, et?.title ?? "", isoTime(b.start), isoTime(b.end), b.timezone, b.name, b.email, b.guests.join(" "), b.place, answers, b.noShow ? "yes" : "", b.hostNote, b.cancelReason, b.canceledBy ?? "", isoTime(b.createdAt)];
  });
  const head = ["Booking ID", "Status", "Event type", "Start (UTC)", "End (UTC)", "Invitee time zone", "Name", "Email", "Guests", "Place", "Answers", "No-show", "Host note", "Cancel reason", "Canceled by", "Created (UTC)"];
  return new Response(csv([head, ...rows]), {
    headers: { "content-type": "text/csv; charset=utf-8", "content-disposition": 'attachment; filename="bookings.csv"', "cache-control": "no-store" },
  });
}

async function hostBooking(r: Route, host: HostRow, id: string): Promise<Response> {
  const b = await bookingById(r.env.DB, host.id, id);
  const et = b && (await eventTypeById(r.env.DB, host.id, b.eventTypeId));
  if (!b || !et) throw notFound("This booking does not exist.");
  return json({ booking: bookingHostView(r.env, host, et, b, Date.now()) });
}

export async function getBooking(r: Route, host: HostRow): Promise<Response> {
  const b = await bookingById(r.env.DB, host.id, pathParam(r.params.id, ID));
  const et = b && (await eventTypeById(r.env.DB, host.id, b.eventTypeId));
  if (!b || !et) throw notFound("This booking does not exist.");
  return json(bookingHostView(r.env, host, et, b, r.now));
}

export async function cancelBooking(r: Route, host: HostRow): Promise<Response> {
  await pageLimit(r.env, "cancel", `${host.id}:${clientIp(r.req)}`, r.now);
  const id = pathParam(r.params.id, ID);
  await locked(r, host.id, { op: "cancel", bookingId: id, reason: v.message(await readJson(r.req)), by: "host" });
  return hostBooking(r, host, id);
}

export async function rescheduleBooking(r: Route, host: HostRow): Promise<Response> {
  await pageLimit(r.env, "reschedule", `${host.id}:${clientIp(r.req)}`, r.now);
  const id = pathParam(r.params.id, ID);
  const start = v.instant((await readJson(r.req)).start, "start");
  await locked(r, host.id, { op: "reschedule", bookingId: id, start, timezone: null, by: "host" });
  return hostBooking(r, host, id);
}

export async function askReschedule(r: Route, host: HostRow): Promise<Response> {
  await pageLimit(r.env, "ask-reschedule", `${host.id}:${clientIp(r.req)}`, r.now);
  const id = pathParam(r.params.id, ID);
  const msg = v.message(await readJson(r.req));
  const b = await bookingById(r.env.DB, host.id, id);
  if (!b) throw notFound("This booking does not exist.");
  if ((b.status !== "confirmed" && b.status !== "pending") || b.start <= r.now) throw invalid("status", "Only a booking that has not started can move.");
  const asked = await r.env.DB.prepare(
    "SELECT 1 FROM jobs WHERE booking_id = ? AND kind = 'notify' AND json_extract(payload, '$.template') = 'ask_reschedule' AND run_at > ?",
  )
    .bind(b.id, r.now - DAY)
    .first();
  if (asked) throw new HttpError(429, "rate_limited", `You asked ${b.name} for a new time less than a day ago. Ask again tomorrow.`);
  await notifyJob(r.env.DB, host.id, b.id, { template: "ask_reschedule", to: "invitee", extra: { message: msg } }, r.now).run();
  flushJobs(r, host.id);
  return hostBooking(r, host, id);
}

export async function approveBooking(r: Route, host: HostRow): Promise<Response> {
  await pageLimit(r.env, "approve", `${host.id}:${clientIp(r.req)}`, r.now);
  const id = pathParam(r.params.id, ID);
  await readJson(r.req);
  await locked(r, host.id, { op: "approve", bookingId: id });
  return hostBooking(r, host, id);
}

export async function declineBooking(r: Route, host: HostRow): Promise<Response> {
  await pageLimit(r.env, "decline", `${host.id}:${clientIp(r.req)}`, r.now);
  const id = pathParam(r.params.id, ID);
  await locked(r, host.id, { op: "decline", bookingId: id, message: v.message(await readJson(r.req)) });
  return hostBooking(r, host, id);
}

export async function patchBooking(r: Route, host: HostRow): Promise<Response> {
  await pageLimit(r.env, "patch-booking", `${host.id}:${clientIp(r.req)}`, r.now);
  const id = pathParam(r.params.id, ID);
  const body = await readJson(r.req);
  const sets: [string, unknown][] = [];
  if (body.noShow !== undefined) sets.push(["no_show", v.bool(body.noShow, "noShow") ? 1 : 0]);
  if (body.hostNote !== undefined) sets.push(["host_note", v.optionalText(body.hostNote, "hostNote", 5000, true)]);
  if (sets.length) {
    await r.env.DB.prepare(`UPDATE bookings SET ${sets.map(([k]) => `${k} = ?`).join(", ")} WHERE host_id = ? AND id = ?`)
      .bind(...sets.map(([, x]) => x), host.id, id)
      .run();
  }
  return getBooking(r, host);
}
