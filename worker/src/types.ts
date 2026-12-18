// The registry index as rustyard-core reads it (`crates/core/src/registry.rs`),
// limited to the fields search needs. Fields with serde defaults are optional here.

export type Os = "windows" | "macos" | "linux";
export const OSES: readonly Os[] = ["windows", "macos", "linux"];

export type Relation = "direct" | "partial";

/** `"grep"` or `{ name = "git", relation = "partial", notes = "..." }`. */
export type Alternative = string | { name: string; relation?: Relation; notes?: string | null };

export interface Manifest {
  id: string;
  name: string;
  description?: string | null;
  category?: string | null;
  alternatives_to?: Alternative[];
  binaries?: string[];
  unofficial?: string | null;
}

export interface Meta {
  description?: string;
  stars?: number;
  platforms?: Os[];
  unofficial?: string | null;
  partial_rust?: boolean;
}

export interface App {
  manifest: Manifest;
  meta?: Meta;
}

export interface Incumbent {
  id: string;
  name: string;
  aliases?: string[];
}

export interface Index {
  schema: number;
  generated_at: string;
  apps: App[];
  incumbents?: Incumbent[];
}

/** `rustyard_core::api` records, passed through as published. */
export type AppRecord = { id: string; category?: string | null } & Record<string, unknown>;
export type IncumbentRecord = { id: string; name: string; aliases: string[] } & Record<string, unknown>;

export interface List<T> {
  schema: number;
  generated_at: string;
  items: T[];
}
