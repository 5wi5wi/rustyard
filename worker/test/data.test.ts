import { afterEach, describe, expect, it, vi } from "vitest";
import { DataUnavailable, REFRESH_MS, Registry } from "../src/data.ts";

const index = { schema: 1, generated_at: "2026-01-01T00:00:00Z", apps: [], incumbents: [] };
const list = { schema: 1, generated_at: "2026-01-01T00:00:00Z", items: [] };

afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe("Registry", () => {
  it("revalidates with If-None-Match and keeps the last good copy when a fetch fails", async () => {
    let now = 1_000_000;
    vi.spyOn(Date, "now").mockImplementation(() => now);
    const seen: { url: string; etag: string | null }[] = [];
    let mode: "ok" | "304" | "fail" = "ok";
    vi.stubGlobal("fetch", async (input: RequestInfo, init?: RequestInit) => {
      const url = String(input);
      seen.push({ url, etag: new Headers(init?.headers).get("if-none-match") });
      if (mode === "fail") return new Response("down", { status: 502 });
      if (mode === "304") return new Response(null, { status: 304 });
      const body = url.endsWith("/index.json") ? index : list;
      return Response.json(body, { headers: { etag: '"v1"' } });
    });
    vi.spyOn(console, "error").mockImplementation(() => {});

    const reg = new Registry("https://data.test/api/v1");
    const first = await reg.snapshot();
    expect(first.index.generated_at).toBe(index.generated_at);
    expect(seen.map((s) => s.etag)).toEqual([null, null, null]);

    // Within 10 minutes: no fetch.
    now += REFRESH_MS - 1;
    await reg.snapshot();
    expect(seen).toHaveLength(3);

    // After 10 minutes: conditional requests, answered in the background.
    now += 1;
    mode = "304";
    const pending: Promise<unknown>[] = [];
    await reg.snapshot((p) => pending.push(p));
    await Promise.all(pending);
    expect(seen.slice(3).map((s) => s.etag)).toEqual(['"v1"', '"v1"', '"v1"']);

    // A failed refresh keeps the data.
    now += REFRESH_MS;
    mode = "fail";
    pending.length = 0;
    const kept = await reg.snapshot((p) => pending.push(p));
    await Promise.all(pending);
    expect(kept.index.generated_at).toBe(index.generated_at);
    expect((await reg.snapshot()).index.generated_at).toBe(index.generated_at);
  });

  it("reports unavailable data when there is no copy yet", async () => {
    vi.stubGlobal("fetch", async () => new Response("down", { status: 502 }));
    vi.spyOn(console, "error").mockImplementation(() => {});
    await expect(new Registry("https://down.test/api/v1").snapshot()).rejects.toBeInstanceOf(DataUnavailable);
  });
});
