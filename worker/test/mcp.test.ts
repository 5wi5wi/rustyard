import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";
import { exports } from "cloudflare:workers";
import { describe, expect, it } from "vitest";

const MCP = "https://api.rustyard.store/mcp";
const HEADERS = { "content-type": "application/json", accept: "application/json, text/event-stream" };

async function rpc(method: string, params: unknown, id: number | null = 1, headers: Record<string, string> = {}) {
  const res = await exports.default.fetch(
    new Request(MCP, {
      method: "POST",
      headers: { ...HEADERS, ...headers },
      body: JSON.stringify(id === null ? { jsonrpc: "2.0", method, params } : { jsonrpc: "2.0", id, method, params }),
    }),
  );
  const text = await res.text();
  return { res, body: text ? JSON.parse(text) : null };
}

describe("MCP over JSON-RPC", () => {
  it("initializes, lists tools and calls them", async () => {
    const init = await rpc("initialize", {
      protocolVersion: "2025-06-18",
      capabilities: {},
      clientInfo: { name: "test", version: "1" },
    });
    expect(init.res.status).toBe(200);
    expect(init.res.headers.get("mcp-session-id")).toBeNull();
    expect(init.res.headers.get("access-control-allow-origin")).toBe("*");
    expect(init.body.result.serverInfo.name).toBe("rustyard");
    expect(init.body.result.instructions).toContain("rustyard mcp");
    expect(init.body.result.capabilities.tools).toBeDefined();
    const version = { "mcp-protocol-version": init.body.result.protocolVersion };

    const note = await rpc("notifications/initialized", {}, null, version);
    expect(note.res.status).toBe(202);

    const list = await rpc("tools/list", {}, 2, version);
    const tools = list.body.result.tools as { name: string; annotations: Record<string, unknown>; description: string }[];
    expect(tools.map((t) => t.name).sort()).toEqual(["find_alternatives", "get_app", "list_categories", "search_apps"]);
    for (const t of tools) {
      expect(t.annotations.readOnlyHint, t.name).toBe(true);
      expect(t.annotations.openWorldHint, t.name).toBe(false);
    }
    expect(tools.find((t) => t.name === "search_apps")!.description).toContain("already uses");

    const call = await rpc("tools/call", { name: "search_apps", arguments: { query: "vscode", limit: 3 } }, 3, version);
    const result = call.body.result;
    expect(result.isError).toBeFalsy();
    expect(result.structuredContent.items).toHaveLength(3);
    expect(result.structuredContent.items[0].id).toBe("zed");
    expect(JSON.parse(result.content[0].text)).toEqual(result.structuredContent);
  });

  it("refuses GET and DELETE", async () => {
    for (const method of ["GET", "DELETE"]) {
      const res = await exports.default.fetch(new Request(MCP, { method, headers: { accept: "text/event-stream" } }));
      expect(res.status, method).toBe(405);
    }
  });
});

describe("MCP with the SDK client", () => {
  async function connect() {
    const client = new Client({ name: "test", version: "1" });
    const transport = new StreamableHTTPClientTransport(new URL(MCP), {
      fetch: (url, init) => exports.default.fetch(new Request(url, init)),
    });
    await client.connect(transport);
    return client;
  }

  it("calls every tool", async () => {
    const client = await connect();
    expect(client.getServerVersion()?.name).toBe("rustyard");

    const search = await client.callTool({ name: "search_apps", arguments: { query: "grep", os: "linux" } });
    const items = (search.structuredContent as { items: { id: string; alternative_to: unknown }[] }).items;
    expect(items[0]!.id).toBe("ripgrep");
    expect(items[0]!.alternative_to).toEqual({ name: "grep", relation: "direct" });
    expect(items.length).toBeLessThanOrEqual(10);

    const app = await client.callTool({ name: "get_app", arguments: { id: "ripgrep" } });
    expect((app.structuredContent as { install: string }).install).toBe("rustyard install ripgrep");

    const missing = await client.callTool({ name: "get_app", arguments: { id: "nope" } });
    expect(missing.isError).toBe(true);

    const alts = await client.callTool({ name: "find_alternatives", arguments: { program: "Visual Studio Code" } });
    expect((alts.structuredContent as { id: string }).id).toBe("vscode");

    const unknown = await client.callTool({ name: "find_alternatives", arguments: { program: "nothing-like-this" } });
    expect(unknown.isError).toBe(true);

    const cats = await client.callTool({ name: "list_categories", arguments: {} });
    const catItems = (cats.structuredContent as { items: { id: string; apps: number }[] }).items;
    expect(catItems.map((c) => c.id)).toEqual([...catItems.map((c) => c.id)].sort());
    expect(catItems.every((c) => c.apps > 0)).toBe(true);

    const bad = await client.callTool({ name: "search_apps", arguments: { query: "x", limit: 1000 } });
    expect(bad.isError).toBe(true);

    await client.close();
  });
});
