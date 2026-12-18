import { describe, expect, it } from "vitest";
import { cmpStr, normalize, search } from "../src/search.ts";
import type { Index } from "../src/types.ts";

function app(id: string, extra: Partial<Index["apps"][number]["manifest"]> = {}, stars = 0) {
  return { manifest: { id, name: id, ...extra }, meta: { stars, platforms: [] } };
}

describe("normalize", () => {
  it("keeps lowercase letters and digits", () => {
    expect(normalize("VS Code")).toBe("vscode");
    expect(normalize("Visual-Studio Code")).toBe("visualstudiocode");
    expect(normalize("Ærlig Øl 2")).toBe("ærligøl2");
    // Rust lowercases one character at a time: no final sigma.
    expect(normalize("ΟΔΟΣ")).toBe("οδοσ");
    // Numbers beyond Nd count (No: superscript two, Nl: Roman numeral).
    expect(normalize("x²Ⅻ")).toBe("x²ⅻ");
  });
});

describe("cmpStr", () => {
  it("orders by code point like Rust", () => {
    expect(cmpStr("Zed", "alacritty")).toBeLessThan(0);
    // U+FF5E sorts before U+1F600 by code point, after it in UTF-16.
    expect(cmpStr("\uff5e", "\u{1f600}")).toBeLessThan(0);
    expect(cmpStr("a", "ab")).toBeLessThan(0);
    expect(cmpStr("a", "a")).toBe(0);
  });
});

describe("search", () => {
  it("counts query length in UTF-8 bytes", () => {
    // "éé" is 4 bytes: long enough for the 500-point substring match, as in Rust.
    const index: Index = { schema: 1, generated_at: "", apps: [app("cafééé")] };
    expect(search(index, "éé").map((h) => h.score)).toEqual([500]);
  });

  it("lets the last matching alternative win in multi-word queries", () => {
    const index: Index = {
      schema: 1,
      generated_at: "",
      apps: [app("x", { alternatives_to: ["foo", { name: "bar", relation: "partial" }] })],
    };
    const [hit] = search(index, "foo bar");
    expect(hit!.score).toBe(800);
    expect(hit!.replaces).toEqual({ name: "bar", relation: "partial" });
  });

  it("breaks ties by stars, then name", () => {
    const index: Index = { schema: 1, generated_at: "", apps: [app("b", {}, 1), app("a", {}, 1), app("c", {}, 5)] };
    expect(search(index, "").map((h) => h.app.manifest.id)).toEqual(["c", "a", "b"]);
  });
});
