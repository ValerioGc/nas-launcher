import { expect } from '@playwright/test';
import { createBdd } from 'playwright-bdd';

const { Given, When, Then } = createBdd();

Given('I open the application', async ({ page }) => {
  await page.goto('/');
});

Then('the page has a title', async ({ page }) => {
  await expect(page).toHaveTitle(/\S/);
});

Then('search engines are asked to stay away', async ({ page, request }) => {
  await expect(page.locator('meta[name="robots"]')).toHaveAttribute('content', /noindex/);
  expect(await (await request.get('/robots.txt')).text()).toContain('Disallow: /');
  const api = await request.get('/api/status');
  expect(api.headers()['x-robots-tag']).toBe(
    'noindex, nofollow, noarchive, nosnippet, noimageindex',
  );
  await expect(page.locator('meta[name="referrer"]')).toHaveAttribute('content', 'no-referrer');
});

When('I drag the mouse over the whole page', async ({ page }) => {
  await expect(page.locator('body')).toContainText(/\S/);
  const { width, height } = page.viewportSize()!;
  await page.mouse.move(2, 2);
  await page.mouse.down();
  await page.mouse.move(width - 2, height - 2, { steps: 10 });
  await page.mouse.up();
});

Then('no text is selected', async ({ page }) => {
  expect(await page.evaluate(() => getSelection()?.toString())).toBe('');
});
