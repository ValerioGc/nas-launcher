import { readdirSync, readFileSync, writeFileSync } from 'node:fs';
import { extname, join } from 'node:path';
import { constants, gzipSync } from 'node:zlib';

const EXTENSIONS = new Set(['.css', '.html', '.js', '.json', '.svg']);

/** Below this size the headers weigh more than what gzip saves. */
const SMALLEST = 1024;

/** Writes a gzip copy beside every text file of a built interface, and returns how many it wrote. */
export function compressInterface(directory) {
  let written = 0;
  for (const entry of readdirSync(directory, { recursive: true, withFileTypes: true })) {
    if (!entry.isFile() || !EXTENSIONS.has(extname(entry.name))) {
      continue;
    }
    const file = join(entry.parentPath, entry.name);
    const content = readFileSync(file);
    const compressed = gzipSync(content, { level: constants.Z_BEST_COMPRESSION });
    if (content.length >= SMALLEST && compressed.length < content.length) {
      writeFileSync(`${file}.gz`, compressed);
      written += 1;
    }
  }
  return written;
}
