// api.rustyard.store: the search API and the remote MCP server.
// Read-only. Requests, queries and bodies are never logged.

import { BadRequest, findAlternatives, getApp, parseLimit, parseOs, searchApps } from "./api.ts";
import { DataUnavailable, registry, type Registry } from "./data.ts";
import { handleMcp } from "./mcp.ts";

export interface Env {
  /** Base URL of the static API files, without a trailing slash. */
  DATA_URL: string;
  /** Workers Rate Limiting binding. Absent in tests and some local setups. */
  RATE_LIMITER?: RateLimit;
}

const SITE = "https://rustyard.store";
const DOCS = `${SITE}/agents/`;
const OPENAPI = `${SITE}/api/v1/openapi.json`;

const CORS: Record<string, string> = {
  "access-control-allow-origin": "*",
  "access-control-allow-methods": "GET, HEAD, POST, OPTIONS",
  "access-control-allow-headers":
    "Content-Type, Accept, Authorization, Mcp-Session-Id, Mcp-Protocol-Version, Last-Event-ID",
  "access-control-expose-headers": "Mcp-Session-Id, Mcp-Protocol-Version, Retry-After",
  "access-control-max-age": "86400",
};

function withCors(res: Response): Response {
  const out = new Response(res.body, res);
  for (const [k, v] of Object.entries(CORS)) out.headers.set(k, v);
  out.headers.set("x-content-type-options", "nosniff");
  return out;
}

/**
 * Who the rate limit counts against: the IPv4 address, or the /64 of an IPv6
 * address, since one IPv6 user usually holds a whole /64.
 */
export function limitKey(ip: string | null): string {
  if (!ip) return "unknown";
  if (!ip.includes(":")) return ip;
  const [head = "", tail = ""] = ip.split("::");
  const left = head ? head.split(":") : [];
  const right = tail ? tail.split(":") : [];
  const groups = ip.includes("::") ? [...left, ...Array(Math.max(0, 8 - left.length - right.length)).fill("0"), ...right] : left;
  return groups
    .slice(0, 4)
    .map((g) => g.toLowerCase().replace(/^0+(?=.)/, ""))
    .join(":") + "::/64";
}

function json(value: unknown, status = 200, headers: Record<string, string> = {}): Response {
  return new Response(JSON.stringify(value), {
    status,
    headers: { "content-type": "application/json; charset=utf-8", ...headers },
  });
}

function error(status: number, message: string, headers: Record<string, string> = {}): Response {
  return json({ error: message }, status, { "cache-control": "no-store", ...headers });
}

/** Responses from registry data may be cached for a few minutes. */
const CACHE = { "cache-control": "public, max-age=300" };

function decode(segment: string): string | undefined {
  try {
    return decodeURIComponent(segment);
  } catch {
    return undefined;
  }
}

async function route(request: Request, env: Env, ctx: ExecutionContext): Promise<Response> {
  const url = new URL(request.url);
  const path = url.pathname.replace(/\/+$/, "") || "/";
  const method = request.method === "HEAD" ? "GET" : request.method;
  const waitUntil = (p: Promise<unknown>) => ctx.waitUntil(p.catch(() => {}));
  const reg: Registry = registry(env.DATA_URL);

  if (path === "/mcp") {
    if (method === "POST") return handleMcp(request, reg, waitUntil);
    // Stateless server: no SSE stream to open and no session to end.
    return error(405, "Use POST for MCP requests.", { allow: "POST, OPTIONS" });
  }
  if (method !== "GET") return error(405, "Only GET is supported here.", { allow: "GET, HEAD, OPTIONS" });

  if (path === "/") {
    return json(
      {
        name: "Rustyard registry API",
        docs: DOCS,
        openapi: OPENAPI,
        mcp: `${url.origin}/mcp`,
        endpoints: ["/v1/search?q=", "/v1/apps/{id}", "/v1/alternatives/{program}"],
      },
      200,
      CACHE,
    );
  }
  if (path === "/openapi.json") return Response.redirect(OPENAPI, 302);

  if (path === "/v1/search") {
    const q = url.searchParams.get("q");
    if (q === null) return error(400, "q is required: a program to replace, an app name or keywords.");
    const params = {
      query: q,
      os: parseOs(url.searchParams.get("os")),
      category: url.searchParams.get("category") ?? undefined,
      limit: parseLimit(url.searchParams.get("limit")),
    };
    return json(searchApps(await reg.snapshot(waitUntil), params), 200, CACHE);
  }

  const app = path.match(/^\/v1\/apps\/([^/]+)$/);
  if (app) {
    const id = decode(app[1]!);
    const detail = id === undefined ? undefined : await getApp(reg, await reg.snapshot(waitUntil), id, waitUntil);
    if (!detail) return error(404, "No application with this id. Search with /v1/search?q=.");
    return json(detail, 200, CACHE);
  }

  const alt = path.match(/^\/v1\/alternatives\/([^/]+)$/);
  if (alt) {
    const program = decode(alt[1]!);
    const inc = program === undefined ? undefined : findAlternatives(await reg.snapshot(waitUntil), program);
    if (!inc) return error(404, "Rustyard does not know this program. Search with /v1/search?q=.");
    return json(inc, 200, CACHE);
  }

  return error(404, `Not found. See ${DOCS}`);
}

export default {
  async fetch(request: Request, env: Env, ctx: ExecutionContext): Promise<Response> {
    if (request.method === "OPTIONS") return new Response(null, { status: 204, headers: CORS });

    if (env.RATE_LIMITER) {
      // Cloudflare sets CF-Connecting-IP at the edge; clients cannot.
      const { success } = await env.RATE_LIMITER.limit({ key: limitKey(request.headers.get("cf-connecting-ip")) });
      if (!success) {
        return withCors(error(429, "Too many requests: the limit is 60 a minute. Try again shortly.", { "retry-after": "60" }));
      }
    }

    let res: Response;
    try {
      res = await route(request, env, ctx);
    } catch (e) {
      if (e instanceof BadRequest) {
        res = error(400, e.message);
      } else if (e instanceof DataUnavailable) {
        res = error(503, "Registry data is not available right now. Try again in a minute.", { "retry-after": "60" });
      } else {
        // The error only, never the request.
        console.error(`internal error: ${e instanceof Error ? e.message : "unknown"}`);
        res = error(500, "Internal error.");
      }
    }
    if (request.method === "HEAD") res = new Response(null, res);
    return withCors(res);
  },
} satisfies ExportedHandler<Env>;
