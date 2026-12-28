// The desktop API: wires modular host, connection, scheduling, booking, and webhook routes.

import { json } from "../http.ts";
import type { Router } from "../router.ts";
import { slotsAnswer, slotsParams } from "../slots.ts";
import { hostView } from "../views.ts";
import { ctx } from "./common.ts";
import {
  approveBooking,
  askReschedule,
  bookingsCsv,
  cancelBooking,
  declineBooking,
  getBooking,
  listBookings,
  patchBooking,
  rescheduleBooking,
} from "./desktop/bookings.ts";
import {
  deleteConnection,
  listCalendars,
  listConnections,
  liveCalendars,
  putCalendars,
  putConnection,
} from "./desktop/connections.ts";
import { patchHost, recover, recoverConfirm, signUp, slugCheck, turnOff } from "./desktop/host.ts";
import {
  deleteEventType,
  deleteSchedule,
  listEventTypes,
  listSchedules,
  liveEventType,
  oneOff,
  putEventType,
  putSchedule,
  singleUse,
} from "./desktop/scheduling.ts";
import { auth } from "./desktop/shared.ts";
import { changes, deleteWebhook, getWebhook, insights, listWebhooks, putWebhook } from "./desktop/webhooks.ts";

export function desktopRoutes(router: Router): void {
  router
    .on("POST", "/api/v1/hosts", signUp)
    .on("GET", "/api/v1/slug-check", slugCheck)
    .on("POST", "/api/v1/recover", recover)
    .on("POST", "/api/v1/recover/confirm", recoverConfirm)
    .on("GET", "/api/v1/host", auth(async (r, host) => json(hostView(r.env, host))))
    .on("PATCH", "/api/v1/host", auth(patchHost))
    .on("DELETE", "/api/v1/host", auth(turnOff))

    .on("GET", "/api/v1/connections", auth(listConnections))
    .on("PUT", "/api/v1/connections/:id", auth(putConnection))
    .on("DELETE", "/api/v1/connections/:id", auth(deleteConnection))
    .on("GET", "/api/v1/connections/:id/calendars", auth(liveCalendars))
    .on("GET", "/api/v1/calendars", auth(listCalendars))
    .on("PUT", "/api/v1/calendars", auth(putCalendars))

    .on("GET", "/api/v1/schedules", auth(listSchedules))
    .on("PUT", "/api/v1/schedules/:id", auth(putSchedule))
    .on("DELETE", "/api/v1/schedules/:id", auth(deleteSchedule))

    .on("GET", "/api/v1/event-types", auth(listEventTypes))
    .on("PUT", "/api/v1/event-types/:id", auth(putEventType))
    .on("DELETE", "/api/v1/event-types/:id", auth(deleteEventType))
    .on("POST", "/api/v1/event-types/:id/single-use", auth(singleUse))
    .on("GET", "/api/v1/event-types/:id/slots", auth(async (r, host) => json(await slotsAnswer(ctx(r, host), await liveEventType(r, host), slotsParams(r.url), null))))
    .on("POST", "/api/v1/one-off", auth(oneOff))

    .on("GET", "/api/v1/bookings", auth(listBookings))
    .on("GET", "/api/v1/bookings.csv", auth(bookingsCsv))
    .on("GET", "/api/v1/bookings/:id", auth(getBooking))
    .on("PATCH", "/api/v1/bookings/:id", auth(patchBooking))
    .on("POST", "/api/v1/bookings/:id/cancel", auth(cancelBooking))
    .on("POST", "/api/v1/bookings/:id/reschedule", auth(rescheduleBooking))
    .on("POST", "/api/v1/bookings/:id/ask-reschedule", auth(askReschedule))
    .on("POST", "/api/v1/bookings/:id/approve", auth(approveBooking))
    .on("POST", "/api/v1/bookings/:id/decline", auth(declineBooking))

    .on("GET", "/api/v1/changes", auth(changes))
    .on("GET", "/api/v1/webhooks", auth(listWebhooks))
    .on("GET", "/api/v1/webhooks/:id", auth(getWebhook))
    .on("PUT", "/api/v1/webhooks/:id", auth(putWebhook))
    .on("DELETE", "/api/v1/webhooks/:id", auth(deleteWebhook))
    .on("GET", "/api/v1/insights", auth(insights));
}
