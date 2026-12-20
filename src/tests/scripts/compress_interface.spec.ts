import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { gunzipSync } from 'node:zlib';
import { afterEach, expect, it } from 'vitest';
import { compressInterface } from '@scripts/release/compress_interface.mjs';

const directory = mkdtempSync(join(tmpdir(), 'compress-interface-'));

afterEach(() => rmSync(directory, { recursive: true, force: true }));

it('writes a gzip copy only beside the text files worth it', () => {
  const script = 'export const answer = 42;\n'.repeat(100);
  mkdirSync(join(directory, 'assets'));
  writeFileSync(join(directory, 'index.html'), '<main></main>');
  writeFileSync(join(directory, 'assets', 'app.js'), script);
  writeFileSync(join(directory, 'assets', 'photo.png'), script);

  expect(compressInterface(directory)).toBe(1);
  expect(readdirSync(join(directory, 'assets')).sort()).toEqual([
    'app.js',
    'app.js.gz',
    'photo.png',
  ]);
  expect(readdirSync(directory).sort()).toEqual(['assets', 'index.html']);
  expect(gunzipSync(readFileSync(join(directory, 'assets', 'app.js.gz'))).toString()).toBe(script);
});
