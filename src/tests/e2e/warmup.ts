import { globSync } from 'node:fs';
import { chromium, type FullConfig } from '@playwright/test';

/**
 * Vite compiles each module on its first request. The lazy pages are loaded once here, so that
 * the first scenarios do not spend their own time waiting for it.
 */
export default async function warmup(config: FullConfig) {
  const pages = globSync(['src/views/*.vue', 'src/apps/*/*.vue']).map((file) => `/${file}`);
  const browser = await chromium.launch();
  try {
    const page = await browser.newPage({ baseURL: config.projects[0]!.use.baseURL });
    await page.goto('/login');
    await page.evaluate((files) => Promise.all(files.map((file) => import(file))), pages);
  } finally {
    await browser.close();
  }
}
