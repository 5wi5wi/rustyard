import { createExecutionContext, waitOnExecutionContext } from "cloudflare:test";
import { env } from "cloudflare:workers";
import { describe, expect, it } from "vitest";
import worker from "../src/index.ts";

describe("rate limiting", () => {
  it("limits per client IP and answers 429 with JSON", async () => {
    const keys: string[] = [];
    const limiter = {
      async limit({ key }: { key: string }) {
        keys.push(key);
        return { success: keys.filter((k) => k === key).length <= 2 };
      },
    };
    const send = async (ip: string) => {
      const ctx = createExecutionContext();
      const res = await worker.fetch(
        new Request("https://api.rustyard.store/v1/search?q=grep", { headers: { "cf-connecting-ip": ip } }),
        { ...env, RATE_LIMITER: limiter as unknown as RateLimit },
        ctx,
      );
      await waitOnExecutionContext(ctx);
      return res;
    };
    expect((await send("192.0.2.1")).status).toBe(200);
    expect((await send("192.0.2.1")).status).toBe(200);
    const limited = await send("192.0.2.1");
    expect(limited.status).toBe(429);
    expect(limited.headers.get("retry-after")).toBe("60");
    expect(limited.headers.get("access-control-allow-origin")).toBe("*");
    expect(typeof ((await limited.json()) as { error: string }).error).toBe("string");
    expect((await send("192.0.2.2")).status).toBe(200);
    expect(keys).toEqual(["192.0.2.1", "192.0.2.1", "192.0.2.1", "192.0.2.2"]);
  });
});
