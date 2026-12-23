// The canonical form of a wire fixture, in TypeScript: object keys
// sorted recursively, array order kept, no whitespace, no trailing newline.
// The Rust hello_fixture test implements the same rules. No dependency.

import { createHash } from "node:crypto";

export type Json = null | boolean | number | string | Json[] | { [key: string]: Json };

/** Keys sorted recursively, array order preserved, no whitespace, UTF-8. */
export function canonicalJson(value: Json): string {
  if (value === null || typeof value !== "object") return JSON.stringify(value);
  if (Array.isArray(value)) return `[${value.map(canonicalJson).join(",")}]`;
  const keys = Object.keys(value).sort();
  const members = keys.map((key) => `${JSON.stringify(key)}:${canonicalJson(/* SAFETY: runtime contract guarantees narrowed type at this boundary */ value[key] as Json)}`);
  return `{${members.join(",")}}`;
}

/** Lowercase sha256 hex of the canonical bytes. */
export function digest(value: Json): string {
  return createHash("sha256").update(canonicalJson(value), "utf8").digest("hex");
}

/** The contract digest: the fixture without `digest` and `senders`. */
export function contractDigest(fixture: Record<string, Json>): string {
  const contract: Record<string, Json> = {};
  for (const key of Object.keys(fixture)) {
    if (key === "digest" || key === "senders") continue;
    contract[key] = fixture[key];
  }
  return digest(contract);
}

// --- strictness -----------------
//
// `ClientControl` carries no `deny_unknown_fields` on purpose — an older or
// foreign frontend must still bind, so the Rust wire type silently DROPS a
// member it does not declare. The strictness therefore lives in the FIXTURE
// gates: the fixture's maximal `client_hello` is the declaration of what a
// hello may carry, and every sender's frame must stay within it. A sender
// carrying something the fixture does not declare is a FINDING to report, not
// a reason to widen the fixture.

/** Every object member of `value` as a dotted path
 * (`capabilities.audio.frame_ms`), sorted and deduplicated. Array indices
 * collapse to `[]`, so two frames whose arrays differ in length still compare
 * on shape. Mirrored in a gateway crate. */
export function memberPaths(value: Json, prefix = ""): string[] {
  const out: string[] = [];
  if (value === null || typeof value !== "object") return out;
  if (Array.isArray(value)) {
    for (const item of value) out.push(...memberPaths(item, `${prefix}[]`));
  } else {
    for (const key of Object.keys(value)) {
      const path = prefix ? `${prefix}.${key}` : key;
      out.push(path);
      out.push(...memberPaths(/* SAFETY: runtime contract guarantees narrowed type at this boundary */ value[key] as Json, path));
    }
  }
  return [...new Set(out)].sort();
}

/** The members `frame` carries that `declared` does not. Empty is the only
 * passing answer; anything else is a member the fixture never declared. */
export function undeclaredMembers(frame: Json, declared: Json): string[] {
  const allowed = new Set(memberPaths(declared));
  return memberPaths(frame).filter((path) => !allowed.has(path));
}
