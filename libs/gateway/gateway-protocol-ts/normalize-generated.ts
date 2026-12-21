import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

/** Canonical transport for ts-rs output; it is not a TypeScript formatter. */
export function canonicalizeGeneratedBindings(directory: string): number {
  let changed = 0;
  for (const entry of readdirSync(directory, { withFileTypes: true })) {
    if (!entry.isFile() || !entry.name.endsWith('.ts')) continue;
    const path = join(directory, entry.name);
    const original = readFileSync(path, 'utf8');
    const canonical = original.replace(/[\t ]+$/gm, '');
    if (canonical !== original) {
      writeFileSync(path, canonical);
      changed += 1;
    }
  }
  return changed;
}

if (import.meta.main) {
  canonicalizeGeneratedBindings(process.argv[2] ?? join(import.meta.dir, 'src', 'generated'));
}
