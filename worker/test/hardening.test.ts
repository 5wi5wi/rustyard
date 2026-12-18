// Regressions for the security review of PR #76.
import { exports } from "cloudflare:workers";
import { afterEach, describe, expect, it, vi } from "vitest";
import { REFRESH_MS, Registry } from "../src/data.ts";
import { limitKey } from "../src/index.ts";

const HEADERS = { "content-type": "application/json", accept: "application/json, text/event-stream" };
const call = (id: number) => ({
  jsonrpc: "2.0",
  id,
  method: "tools/call",
  params: { name: "search_apps", arguments: { query: "grep" } },
});

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("MCP endpoint limits", () => {
  it("refuses JSON-RPC batches", async () => {
    const res = await exports.default.fetch(
      new Request("https://api.rustyard.store/mcp", {
        method: "POST",
        headers: HEADERS,
        body: JSON.stringify([call(1), call(2)]),
      }),
    );
    expect(res.status).toBe(400);
    expect(((await res.json()) as { error: { code: number } }).error.code).toBe(-32600);
  });

  it("refuses bodies over 64 KB, declared or not", async () => {
    const big = JSON.stringify({ ...call(1), padding: "x".repeat(70_000) });
    const declared = await exports.default.fetch(
      new Request("https://api.rustyard.store/mcp", { method: "POST", headers: HEADERS, body: big }),
    );
    expect(declared.status).toBe(413);
    const stream = new ReadableStream({
      start(c) {
        c.enqueue(new TextEncoder().encode(big));
        c.close();
      },
    });
    const undeclared = await exports.default.fetch(
      new Request("https://api.rustyard.store/mcp", { method: "POST", headers: HEADERS, body: stream }),
    );
    expect(undeclared.status).toBe(413);
  });

  it("refuses a 4 MB category", async () => {
    const res = await exports.default.fetch(
      new Request("https://api.rustyard.store/v1/search?q=grep&category=" + "a".repeat(5000)),
    );
    expect(res.status).toBe(400);
  });
});

describe("REST limits and headers", () => {
  it("caps the program name and sends nosniff", async () => {
    const res = await exports.default.fetch(new Request("https://api.rustyard.store/v1/alternatives/" + "a".repeat(16_000)));
    expect(res.status).toBe(400);
    expect(res.headers.get("x-content-type-options")).toBe("nosniff");
  });
});

describe("rate limit key", () => {
  it("is the IPv4 address or the IPv6 /64", () => {
    expect(limitKey("203.0.113.7")).toBe("203.0.113.7");
    expect(limitKey("2001:db8:1:2:aaaa::1")).toBe("2001:db8:1:2::/64");
    expect(limitKey("2001:DB8:1:2:ffff:ffff:ffff:ffff")).toBe("2001:db8:1:2::/64");
    expect(limitKey("2001:db8::1")).toBe("2001:db8:0:0::/64");
    expect(limitKey(null)).toBe("unknown");
  });
});

describe("registry data trust", () => {
  const good = {
    schema: 1,
    generated_at: "2026-01-01T00:00:00Z",
    apps: Array.from({ length: 10 }, (_, i) => ({ manifest: { id: `a${i}`, name: `A${i}` } })),
    incumbents: [{ id: "grep", name: "grep" }],
  };
  const list = { schema: 1, generated_at: "2026-01-01T00:00:00Z", items: [{ id: "a0", name: "grep", aliases: [] }] };

  async function withOrigin(next: () => Response) {
    let now = 1_000_000;
    vi.spyOn(Date, "now").mockImplementation(() => now);
    vi.spyOn(console, "error").mockImplementation(() => {});
    let first = true;
    vi.stubGlobal("fetch", async (input: RequestInfo) => {
      const url = String(input);
      if (!url.endsWith("/index.json")) return Response.json(list);
      if (first) {
        first = false;
        return Response.json(good);
      }
      return next();
    });
    const reg = new Registry("https://data.test/api/v1");
    await reg.snapshot();
    now += REFRESH_MS;
    const pending: Promise<unknown>[] = [];
    await reg.snapshot((p) => pending.push(p));
    await Promise.all(pending);
    return (await reg.snapshot()).index;
  }

  it("keeps the good copy when the file disappears (404)", async () => {
    expect((await withOrigin(() => new Response("gone", { status: 404 }))).apps).toHaveLength(10);
  });

  it("keeps the good copy when one record is broken", async () => {
    const bad = { ...good, apps: [...good.apps, { manifest: { id: "x", name: 123 } }] };
    expect((await withOrigin(() => Response.json(bad))).apps).toHaveLength(10);
  });

  it("keeps the good copy when the registry suddenly shrinks", async () => {
    const empty = { ...good, apps: [] };
    expect((await withOrigin(() => Response.json(empty))).apps).toHaveLength(10);
  });

  it("keeps the good copy when the body is too large", async () => {
    const huge = () => new Response("x", { headers: { "content-length": String(64 * 1024 * 1024) } });
    expect((await withOrigin(huge)).apps).toHaveLength(10);
  });

  it("accepts a normal update", async () => {
    const newer = { ...good, generated_at: "2026-02-01T00:00:00Z" };
    expect((await withOrigin(() => Response.json(newer))).generated_at).toBe("2026-02-01T00:00:00Z");
  });
});
