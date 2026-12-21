import { describe, expect, test } from 'bun:test';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { canonicalizeGeneratedBindings } from './normalize-generated';

const scratch = join(import.meta.dir, '.t');
function fixture(run: (directory: string) => void) {
  mkdirSync(scratch, { recursive: true });
  const directory = mkdtempSync(join(scratch, 'generated-'));
  try { run(directory); } finally { rmSync(directory, { recursive: true }); }
}

describe('ts-rs generated transport canonicalization', () => {
  test('removes trailing horizontal whitespace without changing tokens or final newlines', () => fixture((directory) => {
    const path = join(directory, 'Control.ts');
    writeFileSync(path, '// generated\nexport type Control = { type: "hello", label: "two  spaces" }; \t\n');
    expect(canonicalizeGeneratedBindings(directory)).toBe(1);
    expect(readFileSync(path, 'utf8')).toBe('// generated\nexport type Control = { type: "hello", label: "two  spaces" };\n');
    expect(canonicalizeGeneratedBindings(directory)).toBe(0);
  }));

  test('does not rewrite non-TypeScript files or traverse directories', () => fixture((directory) => {
    writeFileSync(join(directory, 'receipt.json'), '{"value":1}  \n');
    mkdirSync(join(directory, 'nested'));
    writeFileSync(join(directory, 'nested', 'Child.ts'), 'export type Child = 1; \n');
    expect(canonicalizeGeneratedBindings(directory)).toBe(0);
    expect(readFileSync(join(directory, 'receipt.json'), 'utf8')).toBe('{"value":1}  \n');
    expect(readFileSync(join(directory, 'nested', 'Child.ts'), 'utf8')).toBe('export type Child = 1; \n');
  }));

  test('CLI normalizes only the explicit disposable directory', () => fixture((directory) => {
    // Run exact CLI source in a fixture so a default-path regression cannot
    // rewrite this checkout's generated protocol bindings during the RED.
    const script = join(directory, 'normalize-generated.ts');
    writeFileSync(script, readFileSync(join(import.meta.dir, 'normalize-generated.ts')));
    const tracked = join(directory, 'src', 'generated');
    const disposable = join(directory, 'disposable');
    mkdirSync(tracked, { recursive: true });
    mkdirSync(disposable);
    const original = 'export type Version = 4; \t\n';
    writeFileSync(join(tracked, 'Version.ts'), original);
    writeFileSync(join(disposable, 'Version.ts'), original);
    const result = Bun.spawnSync([process.execPath, script, disposable]);
    expect(result.exitCode).toBe(0);
    expect(readFileSync(join(disposable, 'Version.ts'), 'utf8')).toBe('export type Version = 4;\n');
    expect(readFileSync(join(tracked, 'Version.ts'), 'utf8')).toBe(original);
  }));
});
