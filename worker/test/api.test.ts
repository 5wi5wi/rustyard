import { exports } from "cloudflare:workers";
import { describe, expect, it } from "vitest";

const BASE = "https://api.rustyard.store";

async function get(path: string, init?: RequestInit) {
  const res = await exports.default.fetch(new Request(`${BASE}${path}`, init));
  const text = await res.text();
  return { res, body: text ? JSON.parse(text) : null };
}

describe("GET /v1/search", () => {
  it("finds what replaces a program", async () => {
    const { res, body } = await get("/v1/search?q=vscode");
    expect(res.status).toBe(200);
    expect(res.headers.get("access-control-allow-origin")).toBe("*");
    expect(res.headers.get("content-type")).toContain("application/json");
    expect(body.schema).toBe(1);
    expect(body.query).toBe("vscode");
    expect(typeof body.generated_at).toBe("string");
    expect(body.items[0].id).toBe("zed");
    expect(body.items[0].alternative_to).toEqual({ name: "VS Code", relation: "partial" });
    expect(body.items[0].page).toBe("https://rustyard.store/apps/zed/");
    expect(body.items[0].install).toBe("rustyard install zed");
  });

  it("ranks like rustyard search", async () => {
    for (const [q, top] of [
      ["VS Code", "zed"],
      ["grep", "ripgrep"],
      ["ls", "eza"],
      ["cat", "bat"],
      ["find", "fd"],
      ["tmux", "zellij"],
      ["bash", "nushell"],
      ["git", "jj"],
      ["replace grep", "ripgrep"],
      ["rg", "ripgrep"],
    ]) {
      const { body } = await get(`/v1/search?q=${encodeURIComponent(q!)}`);
      expect(body.items[0]?.id, q).toBe(top);
    }
    const { body } = await get("/v1/search?q=Elasticsearch");
    expect(body.items.slice(0, 2).map((i: { id: string }) => i.id).sort()).toEqual(["meilisearch", "quickwit"]);
  });

  it("names a match by name without alternative_to", async () => {
    const { body } = await get("/v1/search?q=ripgrep");
    expect(body.items[0].id).toBe("ripgrep");
    expect(body.items[0].alternative_to).toBeNull();
  });

  it("applies limit, category and os", async () => {
    const all = (await get("/v1/search?q=&limit=100")).body.items;
    expect(all).toHaveLength(100);
    expect((await get("/v1/search?q=")).body.items).toHaveLength(20);
    expect((await get("/v1/search?q=grep&limit=1")).body.items).toHaveLength(1);
    const editors = (await get("/v1/search?q=&category=terminal&limit=100")).body.items;
    expect(editors.length).toBeGreaterThan(0);
    expect(editors.every((i: { category: string }) => i.category === "terminal")).toBe(true);
    const mac = (await get("/v1/search?q=&os=macos&limit=100")).body.items;
    // The +20 bonus puts every macOS app before the rest.
    const firstOther = mac.findIndex((i: { platforms: string[] }) => !i.platforms.includes("macos"));
    if (firstOther >= 0) expect(mac.slice(firstOther).every((i: { platforms: string[] }) => !i.platforms.includes("macos"))).toBe(true);
  });

  it("returns an empty list when nothing matches", async () => {
    const { res, body } = await get("/v1/search?q=qqqqqqqqzzzz");
    expect(res.status).toBe(200);
    expect(body.items).toEqual([]);
  });

  it("rejects bad parameters with a JSON error", async () => {
    for (const path of [
      "/v1/search",
      `/v1/search?q=${"a".repeat(201)}`,
      "/v1/search?q=x&os=beos",
      "/v1/search?q=x&limit=0",
      "/v1/search?q=x&limit=101",
      "/v1/search?q=x&limit=ten",
    ]) {
      const { res, body } = await get(path);
      expect(res.status, path).toBe(400);
      expect(typeof body.error).toBe("string");
      expect(res.headers.get("access-control-allow-origin")).toBe("*");
    }
    expect((await get(`/v1/search?q=${"a".repeat(200)}`)).res.status).toBe(200);
  });
});

describe("GET /v1/apps/:id", () => {
  it("returns the app with its files", async () => {
    const { res, body } = await get("/v1/apps/ripgrep");
    expect(res.status).toBe(200);
    expect(body.id).toBe("ripgrep");
    expect(Array.isArray(body.files)).toBe(true);
    expect(body.binaries).toContain("rg");
  });

  it("404s on an unknown id", async () => {
    for (const id of ["nope", "..%2Fapps", "%E0%A4%A"]) {
      const { res, body } = await get(`/v1/apps/${id}`);
      expect(res.status, id).toBe(404);
      expect(typeof body.error).toBe("string");
    }
  });
});

describe("GET /v1/alternatives/:program", () => {
  it("matches id, name and alias", async () => {
    for (const p of ["vscode", "VS Code", "Visual%20Studio%20Code", "code"]) {
      const { res, body } = await get(`/v1/alternatives/${p}`);
      expect(res.status, p).toBe(200);
      expect(body.id).toBe("vscode");
      expect(body.alternatives[0].id).toBe("zed");
    }
  });

  it("404s on an unknown program", async () => {
    const { res, body } = await get("/v1/alternatives/notepad-plus-plus-9000");
    expect(res.status).toBe(404);
    expect(typeof body.error).toBe("string");
  });
});

describe("HTTP", () => {
  it("answers CORS preflight", async () => {
    const res = await exports.default.fetch(
      new Request(`${BASE}/mcp`, {
        method: "OPTIONS",
        headers: { origin: "https://example.com", "access-control-request-method": "POST" },
      }),
    );
    expect(res.status).toBe(204);
    expect(res.headers.get("access-control-allow-origin")).toBe("*");
    expect(res.headers.get("access-control-allow-headers")).toContain("Mcp-Protocol-Version");
  });

  it("points to the docs", async () => {
    const { res, body } = await get("/");
    expect(res.status).toBe(200);
    expect(body.docs).toBe("https://rustyard.store/agents/");
    const spec = await exports.default.fetch(new Request(`${BASE}/openapi.json`, { redirect: "manual" }));
    expect(spec.status).toBe(302);
    expect(spec.headers.get("location")).toBe("https://rustyard.store/api/v1/openapi.json");
  });

  it("returns JSON 404 and 405", async () => {
    expect((await get("/v2/search?q=x")).res.status).toBe(404);
    const post = await get("/v1/search?q=x", { method: "POST" });
    expect(post.res.status).toBe(405);
    expect(typeof post.body.error).toBe("string");
  });

  it("answers HEAD without a body", async () => {
    const res = await exports.default.fetch(new Request(`${BASE}/v1/search?q=grep`, { method: "HEAD" }));
    expect(res.status).toBe(200);
    expect(await res.text()).toBe("");
  });
});
