// JSON answers and the error shape of API.md.

export type ErrorCode =
  | "bad_request"
  | "unauthorized"
  | "not_found"
  | "taken"
  | "slug_taken"
  | "email_taken"
  | "in_use"
  | "gone"
  | "invalid"
  | "too_late"
  | "rate_limited"
  | "bot_check"
  | "calendar_unreachable";

export interface ErrorBody {
  error: ErrorCode;
  message: string;
  field?: string;
}

export class HttpError extends Error {
  status: number;
  code: ErrorCode;
  field?: string;

  constructor(status: number, code: ErrorCode, message: string, field?: string) {
    super(message);
    this.status = status;
    this.code = code;
    this.field = field;
  }

  body(): ErrorBody {
    return this.field ? { error: this.code, message: this.message, field: this.field } : { error: this.code, message: this.message };
  }
}

const badRequest = (message: string) => new HttpError(400, "bad_request", message);
export const unauthorized = () => new HttpError(401, "unauthorized", "Sign in again.");
export const notFound = (message = "This link no longer works.") => new HttpError(404, "not_found", message);
export const gone = (message = "This link no longer works.") => new HttpError(410, "gone", message);
export const invalid = (field: string, message: string) => new HttpError(422, "invalid", message, field);
export const taken = () => new HttpError(409, "taken", "This time was just taken. Pick another time.");
export const tooLate = (message: string) => new HttpError(422, "too_late", message);
export const unreachable = (message: string) => new HttpError(503, "calendar_unreachable", message);

export function json(data: unknown, status = 200, headers: HeadersInit = {}): Response {
  const h = new Headers(headers);
  h.set("content-type", "application/json; charset=utf-8");
  h.set("cache-control", "no-store");
  return new Response(JSON.stringify(data), { status, headers: h });
}

export function errorResponse(e: HttpError): Response {
  const headers: HeadersInit = e.status === 429 ? { "retry-after": "60" } : {};
  return json(e.body(), e.status, headers);
}

/** Streams a body up to `limit` bytes, canceling immediately if exceeded. */
export async function readBounded(body: ReadableStream<Uint8Array> | null, limit: number): Promise<Uint8Array | null> {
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

/** The JSON body as an object, refusing other types, bodies over `limit` bytes and bad JSON. */
export async function readJson(req: Request, limit = 64 * 1024): Promise<Record<string, unknown>> {
  const declared = Number(req.headers.get("content-length") ?? "0");
  if (declared > limit) throw new HttpError(413, "bad_request", "The request is too large.");
  const bytes = await readBounded(req.body, limit);
  if (bytes === null) throw new HttpError(413, "bad_request", "The request is too large.");
  if (bytes.byteLength === 0) return {};
  let value: unknown;
  try {
    value = JSON.parse(new TextDecoder("utf-8", { fatal: true, ignoreBOM: false }).decode(bytes));
  } catch {
    throw badRequest("The body is not valid JSON.");
  }
  if (typeof value !== "object" || value === null || Array.isArray(value)) throw badRequest("The body must be a JSON object.");
  return value as Record<string, unknown>;
}
