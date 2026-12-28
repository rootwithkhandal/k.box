// Calendar connection and selection routes.

import { connectionAad, markConnectionError, openConnection } from "../../busy.ts";
import { calendarClient } from "../../calendars/index.ts";
import { CalendarError } from "../../calendars/types.ts";
import { hostKey, seal } from "../../crypto.ts";
import type { CalendarRow, ConnectionRow, HostRow } from "../../db.ts";
import { isDev } from "../../env.ts";
import { invalid, json, notFound, readJson, unreachable } from "../../http.ts";
import { clientIp, pageLimit } from "../../ratelimit.ts";
import type { Route } from "../../router.ts";
import * as v from "../../validate.ts";
import { ctx, ID, locked, pathParam } from "../common.ts";
import { noContent } from "./shared.ts";

const connectionView = (c: ConnectionRow) => ({ id: c.id, kind: c.kind, account: c.account, status: c.status, error: c.error });

export async function putConnection(r: Route, host: HostRow): Promise<Response> {
  await pageLimit(r.env, "conn-put", `${host.id}:${clientIp(r.req)}`, r.now);
  const id = v.appId(r.params.id, "id");
  const input = v.connection(await readJson(r.req), isDev(r.env));
  try {
    await calendarClient(r.env, input.secret, input.account, host.timezone).check();
  } catch (e) {
    if (!(e instanceof CalendarError)) throw e;
    if (e.kind === "unreachable") throw unreachable("The calendar cannot be reached now. Try again in a few minutes.");
    const field = e.field ?? (input.secret.kind === "google" ? "refreshToken" : e.kind === "auth" ? "password" : "url");
    throw invalid(field, e.kind === "auth" ? "The calendar refused this sign-in." : "The calendar did not accept this address.");
  }
  const sealed = await seal(await hostKey(r.env.MASTER_KEY, host.id), JSON.stringify(input.secret), connectionAad(host.id, id));
  await locked(r, host.id, { op: "putConnection", id, kind: input.secret.kind, account: input.account, sealed, now: r.now });
  return json({ connection: { id, kind: input.secret.kind, account: input.account, status: "ok", error: null } });
}

export async function deleteConnection(r: Route, host: HostRow): Promise<Response> {
  const id = pathParam(r.params.id, ID);
  await locked(r, host.id, { op: "deleteConnection", id });
  return noContent();
}

export async function listConnections(r: Route, host: HostRow): Promise<Response> {
  const { results } = await r.env.DB.prepare("SELECT * FROM connections WHERE host_id = ? ORDER BY id").bind(host.id).all<ConnectionRow>();
  return json({ connections: results.map(connectionView) });
}

export async function liveCalendars(r: Route, host: HostRow): Promise<Response> {
  await pageLimit(r.env, "cal-live", `${host.id}:${clientIp(r.req)}`, r.now);
  const row = await r.env.DB.prepare("SELECT * FROM connections WHERE host_id = ? AND id = ?").bind(host.id, pathParam(r.params.id, ID)).first<ConnectionRow>();
  if (!row) throw notFound("This connection does not exist.");
  const c = ctx(r, host);
  try {
    return json({ calendars: await (await openConnection(c, row)).listCalendars() });
  } catch (e) {
    if (!(e instanceof CalendarError)) throw e;
    console.warn("calendar list failed", row.kind, e.kind, e.message);
    await markConnectionError(c, row, e);
    throw unreachable(e.kind === "auth" ? "Booking cannot reach this calendar. Sign in again." : "The calendar cannot be reached now. Try again in a few minutes.");
  }
}

const calendarView = (c: CalendarRow) => ({ connectionId: c.connection_id, remoteId: c.remote_id, name: c.name, checkBusy: c.check_busy === 1, target: c.target === 1 });

export async function listCalendars(r: Route, host: HostRow): Promise<Response> {
  const { results } = await r.env.DB.prepare("SELECT * FROM calendars WHERE host_id = ? ORDER BY connection_id, name").bind(host.id).all<CalendarRow>();
  return json({ calendars: results.map(calendarView) });
}

export async function putCalendars(r: Route, host: HostRow): Promise<Response> {
  const choices = v.calendars(await readJson(r.req));
  const { results } = await r.env.DB.prepare("SELECT id FROM connections WHERE host_id = ?").bind(host.id).all<{ id: string }>();
  const known = new Set(results.map((x) => x.id));
  choices.forEach((c, i) => {
    if (!known.has(c.connectionId)) throw invalid(`calendars.${i}.connectionId`, "Upload this account's calendar access first.");
  });
  const insert = r.env.DB.prepare("INSERT INTO calendars (host_id, connection_id, remote_id, name, check_busy, target) VALUES (?, ?, ?, ?, ?, ?)");
  await r.env.DB.batch([
    r.env.DB.prepare("DELETE FROM calendars WHERE host_id = ?").bind(host.id),
    // Other calendars block other times: the next page reads them.
    r.env.DB.prepare("DELETE FROM busy_window WHERE host_id = ?").bind(host.id),
    ...choices.map((c) => insert.bind(host.id, c.connectionId, c.remoteId, c.name, c.checkBusy ? 1 : 0, c.target ? 1 : 0)),
  ]);
  return listCalendars(r, host);
}
