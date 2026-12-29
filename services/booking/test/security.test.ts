import { test } from "node:test";
import assert from "node:assert/strict";
import { caldavClient } from "../src/calendars/caldav.ts";
import { CalendarError } from "../src/calendars/types.ts";
import { HttpError } from "../src/http.ts";
import { auth } from "../src/routes/desktop/shared.ts";
import type { Route } from "../src/router.ts";
import { addHost, NOW, setup } from "./fakes/mail.ts";
import "./fakes/workers.ts";

const { patchHost } = await import("../src/routes/desktop/host.ts");

test("caldav free-busy-query rejects oversized responses", async () => {
  const realFetch = globalThis.fetch;
  globalThis.fetch = async () =>
    new Response("A".repeat(2 * 1024 * 1024 + 16), {
      status: 200,
      headers: { "content-type": "text/calendar" },
    });
  try {
    const client = caldavClient(
      { url: "https://cal.example.com/dav/", username: "u", password: "p" },
      { zone: "UTC", self: "u@example.com" },
    );
    await assert.rejects(
      client.busy(["https://cal.example.com/dav/main/"], { start: NOW, end: NOW + 3_600_000 }),
      (e) => e instanceof CalendarError && e.kind === "rejected" && /too large/i.test(e.message),
    );
  } finally {
    globalThis.fetch = realFetch;
  }
});

test("patchHost lowercases email and returns 409 email_taken on duplicate", async () => {
  const { env } = setup();
  const h1 = await addHost(env, "h1");
  const h2 = await addHost(env, "h2");
  const req = (body: object) =>
    new Request("https://book.example.com/api/v1/host", {
      method: "PATCH",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(body),
    });
  const route = (body: object) =>
    ({ req: req(body), env, url: new URL("https://book.example.com/api/v1/host"), params: {}, now: NOW, exec: { waitUntil() {} } }) as unknown as Route;

  const ok = await patchHost(route({ email: "NewH2@Example.COM" }), h2);
  assert.equal(ok.status, 200);
  const stored = await env.DB.prepare("SELECT email FROM hosts WHERE id = ?").bind(h2.id).first<{ email: string }>();
  assert.equal(stored?.email, "newh2@example.com");

  await assert.rejects(
    patchHost(route({ email: h1.email }), h2),
    (e) => e instanceof HttpError && e.status === 409 && e.code === "email_taken",
  );
});

test("auth charges malformed headers to auth-bad without touching auth bucket", async () => {
  const { env } = setup();
  const seen: string[] = [];
  env.PAGE_LIMIT = {
    async limit({ key }: { key: string }) {
      seen.push(key);
      return { success: true };
    },
  } as RateLimit;
  const wrapped = auth(async () => new Response("ok"));
  const req = new Request("https://book.example.com/api/v1/host", {
    headers: { authorization: "Bearer not-a-valid-key", "cf-connecting-ip": "203.0.113.10" },
  });
  const r = { req, env, url: new URL(req.url), params: {}, now: NOW, exec: { waitUntil() {} } } as unknown as Route;
  await assert.rejects(wrapped(r), (e) => e instanceof HttpError && e.status === 401);
  assert.deepEqual(seen, ["auth-bad:203.0.113.10"]);
});
