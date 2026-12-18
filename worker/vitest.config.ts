import { readFileSync } from "node:fs";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { cloudflareTest } from "@cloudflare/vitest-plugin";
import { defineConfig } from "vitest/config";

/** Stands in for https://rustyard.store/api/v1 in tests. */
export const FIXTURES_URL = "https://fixtures.test/api/v1";
const dir = join(import.meta.dirname, "test/fixtures");
// The Worker as wrangler.jsonc describes it, minus the rate limiter: tests
// send more than 60 requests a minute. test/ratelimit.test.ts covers it.
const compatibilityDate = readFileSync(join(import.meta.dirname, "wrangler.jsonc"), "utf8").match(
  /"compatibility_date":\s*"([^"]+)"/,
)![1];

export default defineConfig({
  plugins: [
    cloudflareTest({
      main: "./src/index.ts",
      miniflare: {
        compatibilityDate,
        bindings: { DATA_URL: FIXTURES_URL },
        // Every outbound fetch from the Worker lands here: serve test/fixtures/.
        outboundService: async (request: Request) => {
          const url = new URL(request.url);
          if (`${url.origin}${url.pathname}`.startsWith(`${FIXTURES_URL}/`)) {
            const file = decodeURIComponent(url.pathname.slice(new URL(FIXTURES_URL).pathname.length + 1));
            if (!file.includes("..")) {
              try {
                const body = await readFile(join(dir, file));
                const etag = `"${body.length}"`;
                if (request.headers.get("if-none-match") === etag) return new Response(null, { status: 304 });
                return new Response(body, { headers: { "content-type": "application/json", etag } });
              } catch {
                // fall through to 404
              }
            }
          }
          return new Response("not found", { status: 404 });
        },
      },
    }),
  ],
});
