import { openConsole } from './auth_helpers';
import { handleNotificationToasts } from './toast_helpers';
import { readFileSync } from 'node:fs';
import { expect, type Page } from '@playwright/test';
import { createBdd } from 'playwright-bdd';
const { Given, When, Then } = createBdd();

let updateNotice = '';

When('I change the general settings and the widget refresh', async ({ page, request }) => {
  const toast = await handleNotificationToasts(page);
  await openConsole(page);
  await page.getByTestId('header_menu_toggle').click();
  await page.getByTestId('app_menu_settings').click();

  await expect(page.getByRole('heading', { name: 'Generali' })).toBeVisible();
  await page.getByTestId('settings_theme').selectOption('dark');
  await page.getByTestId('settings_theme_name').selectOption('midnight');

  const saving = page.waitForResponse(
    (answer) =>
      answer.url().endsWith('/api/settings/general') &&
      answer.request().method() === 'PUT' &&
      answer.request().postDataJSON()?.background?.direction === 90,
  );
  await page.getByTestId('settings_clock_desktop').click();
  await expect(page.getByTestId('header_clock')).toHaveCount(0);
  await page.getByTestId('settings_clock_position_bottomRight').click();
  await page.getByTestId('settings_clock_header').click();
  await page.getByTestId('settings_clock_format_h12').click();
  await page.getByTestId('settings_glass').click();
  await page.getByTestId('settings_glass_level').fill('80');
  await page.getByTestId('settings_background_pattern').selectOption('rings');
  await page.getByText('A destra', { exact: true }).click();
  const saved = await saving;
  expect(saved.ok()).toBe(true);
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect(page.locator('html')).toHaveAttribute('data-palette', 'midnight');
  const general = saved.request().postDataJSON();
  expect(general.background.pattern).toBe('rings');
  expect(general.themes.dark).toBe('midnight');
  expect(general.clock).toBe('header');
  expect(general.clockPosition).toBe('bottomRight');
  expect(general.glassLevel).toBe(80);
  await expect(page.locator('html')).toHaveAttribute('data-glass', 'true');
  await expect(page.getByTestId('header_clock')).toContainText(/[AP]M/);

  await page.getByRole('button', { name: 'Alimentazione', exact: true }).click();
  const rulesOn = page.getByTestId('power_enabled_input');
  const wasOn = await rulesOn.isChecked();
  if (!wasOn) {
    await expect(page.getByTestId('power_rule_open')).toBeDisabled();
    await page.getByTestId('power_enabled').click();
  }
  await page.getByTestId('power_rule_open').click();
  await page.getByTestId('power_rule_day').selectOption('sunday');
  await page.getByTestId('power_rule_time').fill('03:15');
  await page.getByTestId('power_rule_action_restart').click();
  await page.getByTestId('power_rule_add').click();
  await expect(page.getByTestId('power_rules')).toContainText('03:15');
  const power = await (await request.get('/api/settings/power')).json();
  expect(power.rules.at(-1)).toMatchObject({ day: 'sunday', time: '03:15', action: 'restart' });
  await page.getByRole('button', { name: 'Rimuovi Domenica 03:15' }).click();
  await expect
    .poll(async () => (await (await request.get('/api/settings/power')).json()).rules.length)
    .toBe(power.rules.length - 1);
  if (!wasOn) {
    await page.getByTestId('power_enabled').click();
    await expect
      .poll(async () => (await (await request.get('/api/settings/power')).json()).enabled)
      .toBe(false);
  }

  await page.getByRole('button', { name: 'Aggiornamenti', exact: true }).click();
  await expect(page.getByTestId('system_updates_readonly')).toContainText(
    'non disponibile in questa installazione',
  );

  await expect(page.getByTestId('system_updates_refresh')).toBeDisabled();
  await expect(page.getByTestId('system_updates_checked')).toHaveText('Nessun controllo eseguito');

  await expect(page.getByTestId('launcher_token_state')).toHaveText('Configurato');
  await expect(page.getByTestId('launcher_token')).not.toContainText('e2e');

  await page.removeLocatorHandler(toast);
  await page.getByTestId('header_task_toggle').click();
  await page.getByTestId('widget_settings_toggle').click();
  await page.getByTestId('widget_polling').fill('30');
  await page.getByTestId('widget_settings_save').click();
  await expect
    .poll(async () => (await (await request.get('/api/settings/widgets')).json()).pollingSeconds)
    .toBe(30);
  await request.put('/api/settings/widgets', { data: { pollingSeconds: 10 } });
  await page.getByTestId('widget_close').click();
});

Then(
  'the network section shows the connection and its wireless networks',
  async ({ page, request }) => {
    try {
      await handleNotificationToasts(page);
      await page.getByTestId('header_menu_toggle').click();
      await page.getByTestId('app_menu_settings').click();
      await page.getByRole('button', { name: 'Rete', exact: true }).click();

      const network = await (await request.get('/api/network')).json();
      const expected =
        network.connection.kind === 'wifi' ? (network.connection.ssid ?? 'Wi-Fi') : 'Rete via cavo';
      await expect(page.getByTestId('network_name')).toHaveText(expected);
      await expect(page.getByTestId('network_details')).toContainText(network.connection.interface);
      await expect(page.getByTestId('network_details')).toContainText(network.connection.ipv4);

      await expect(page.getByTestId('network_scan')).toBeEnabled();
      const [scan] = await Promise.all([
        page.waitForResponse(
          (answer) =>
            answer.url().endsWith('/api/network/scan') && answer.request().method() === 'POST',
        ),
        page.getByTestId('network_scan').click(),
      ]);
      expect(scan.status()).toBe(200);

      if (!network.canConnect) {
        await expect(page.getByTestId('network_readonly')).toBeVisible();
        await expect(page.locator('[data-testid^="network_connect_"]')).toHaveCount(0);
      }
    } finally {
      const general = await (await request.get('/api/settings/general')).json();
      await request.put('/api/settings/general', {
        data: {
          ...general,
          theme: 'system',
          themes: { light: 'default', dark: 'default' },
          language: 'it',
          createShortcut: false,
          desktopIconSize: 'large',
          clock: 'off',
          clockDate: false,
          clockPosition: 'top',
          clockFormat: 'h24',
          glass: false,
          glassLevel: 50,
          background: { ...general.background, pattern: 'multiple' },
        },
      });
      await request.put('/api/settings/widgets', { data: { pollingSeconds: 10 } });
    }
  },
);

When('I open the recovery section of the settings', async ({ page }) => {
  await openConsole(page);
  await page.getByTestId('header_menu_toggle').click();
  await page.getByTestId('app_menu_settings').click();
  await page.getByRole('button', { name: 'Ripristino', exact: true }).click();
  await expect(page.getByTestId('factory_reset')).toBeVisible();
});

Then('the factory reset says it is disabled on this installation', async ({ page }) => {
  await expect(page.getByTestId('factory_reset_unavailable')).toContainText(
    'Ripristino non disponibile',
  );
  await expect(page.getByTestId('factory_reset_button')).toBeDisabled();
  await expect(page.getByTestId('removal_unavailable')).toContainText(
    'Disinstallazione non disponibile',
  );
  await expect(page.getByTestId('removal_button')).toBeDisabled();
});

Given('the NAS can be removed from its settings', async ({ page }) => {
  await page.route('**/auth/confirm', (route) => route.fulfill({ json: { code: 'e2e' } }));
  await page.route('**/api/system/removal', (route) =>
    route.fulfill({ json: { available: true, reason: null, running: false, failed: false } }),
  );
});

When('I confirm the removal with the password', async ({ page }) => {
  await page.getByTestId('removal_button').click();
  await expect(page.getByTestId('removal_form')).toContainText('Account, sessioni');
  await expect(page.getByTestId('removal_confirm')).toBeDisabled();
  await page.getByTestId('removal_password').fill('long enough');
  await page.getByTestId('removal_confirm').click();
});

Then('the removal goes on and says that the interface goes away', async ({ page }) => {
  await expect(page.getByTestId('removal_running')).toContainText('Disinstallazione in corso');
  await expect(page.getByTestId('common_modal_close')).toHaveCount(0);
});

Given('the NAS can be reset but the gateway refuses the password', async ({ page }) => {
  await page.route('**/api/system/reset', (route) =>
    route.request().method() === 'POST'
      ? route.abort()
      : route.fulfill({ json: { available: true, reason: null } }),
  );
  await page.route('**/auth/confirm', (route) =>
    route.fulfill({ status: 403, json: { error: 'wrong password' } }),
  );
});

When('I confirm the factory reset with a wrong password', async ({ page }) => {
  await page.getByTestId('factory_reset_button').click();
  await expect(page.getByTestId('factory_reset_confirm')).toBeDisabled();
  await page.getByTestId('factory_reset_password').fill('not the one');
  await page.getByTestId('factory_reset_confirm').click();
});

Then('the reset is not started and the password is asked again', async ({ page }) => {
  await expect(page.getByTestId('factory_reset_failed')).toHaveText('La password non è corretta.');
  await expect(page.getByTestId('factory_reset_password')).toHaveValue('');
  await expect(page.getByTestId('factory_reset_running')).toHaveCount(0);
});

const ACCOUNT_PASSWORD = 'long enough';
const FILE_PASSWORD = 'only for the file';
const exportedConfig = new WeakMap<Page, unknown>();
const importedConfig = new WeakMap<Page, unknown>();
const exportedFile = new WeakMap<Page, string>();

Given('the gateway checks the password as the NAS does', async ({ page }) => {
  await page.route('**/auth/confirm', (route) =>
    route.request().postDataJSON().password === ACCOUNT_PASSWORD
      ? route.fulfill({ json: { code: 'e2e' } })
      : route.fulfill({ status: 403, json: { error: 'wrong password' } }),
  );
  await page.route('**/api/system/config', async (route) => {
    const request = route.request();
    if (request.headers()['x-nas-confirmation'] !== 'e2e') {
      await route.fulfill({ status: 403, json: { error: 'confirm the password first' } });
    } else if (request.method() === 'GET') {
      const answer = await route.fetch({
        headers: { ...request.headers(), 'x-nas-reauthenticated': 'admin' },
      });
      exportedConfig.set(page, await answer.json());
      await route.fulfill({ response: answer });
    } else {
      importedConfig.set(page, request.postDataJSON());
      await route.fulfill({ json: request.postDataJSON() });
    }
  });
});

When('I export the configuration encrypted with a password for the file', async ({ page }) => {
  await page.getByTestId('config_export_button').click();
  await page.getByTestId('config_password').fill(ACCOUNT_PASSWORD);
  await page.getByTestId('config_file_password').fill(FILE_PASSWORD);
  const download = page.waitForEvent('download');
  await page.getByTestId('config_transfer_confirm').click();
  const file = await (await download).path();
  await expect(page.getByTestId('config_exported')).toContainText('nas-os-config-');
  expect(readFileSync(file, 'utf8')).not.toContain('"theme"');
  exportedFile.set(page, file);
  await page.getByTestId('common_modal_close').click();
});

When('I import the exported file', async ({ page }) => {
  await page.getByTestId('config_import_button').click();
  await page.getByTestId('config_file').setInputFiles(exportedFile.get(page) ?? '');
  await page.getByTestId('config_file_password').fill(FILE_PASSWORD);
  await page.getByTestId('config_password').fill(ACCOUNT_PASSWORD);
  await page.getByTestId('config_transfer_confirm').click();
});

Then('the launcher receives the configuration it exported', async ({ page }) => {
  await expect.poll(() => importedConfig.get(page)).toEqual(exportedConfig.get(page));
  expect(JSON.stringify(exportedConfig.get(page))).not.toContain('nasName');
});

When('I turn on the check of the updates at the start of the NAS', async ({ page, request }) => {
  await handleNotificationToasts(page);
  await openConsole(page);
  await page.getByTestId('header_menu_toggle').click();
  await page.getByTestId('app_menu_settings').click();
  await page.getByRole('button', { name: 'Aggiornamenti', exact: true }).click();
  const card = page.getByTestId('automatic_check');
  await expect(card.getByTestId('updates_frequency')).toBeDisabled();
  await card.getByTestId('updates_on_start').click();
  const saved = async () => (await request.get('/api/settings/update-check')).json();
  await expect.poll(async () => (await saved()).onStart).toBe(true);
  await expect(card.getByTestId('updates_on_start_input')).toBeEnabled();
  await card.getByTestId('updates_on_start').click();
  await expect.poll(async () => (await saved()).onStart).toBe(false);
  await page.getByRole('button', { name: 'Generali', exact: true }).click();
  await expect(card).toHaveCount(0);
});

When('the check finds updates to install', async ({ request }) => {
  const recorded = await request.post('/api/notifications', {
    data: {
      source: 'nas-system-settings',
      title: 'Updates to install (3)',
      message: 'Updates can be installed.',
      tone: 'info',
      key: 'updatesAvailable',
      params: { count: '3', security: '1', areas: 'nas,systemSecurity' },
    },
  });
  expect(recorded.ok()).toBe(true);
  updateNotice = (await recorded.json()).id;
});

Then('the notification opens the updates section of the settings', async ({ page, request }) => {
  await page.getByTestId('header_menu_toggle').click();
  await page.getByTestId('app_menu_app_nas-notification-manager').click();
  await page
    .getByTestId(`notification_${updateNotice}`)
    .getByTestId(`notice_link_${updateNotice}`)
    .click();
  await expect(page.getByTestId('automatic_check')).toBeVisible();
  await request.delete(`/api/notifications/${updateNotice}`);
});

Given('the system has many packages to update', async ({ page }) => {
  const packages = Array.from({ length: 40 }, (_, index) => ({
    id: `package-${index}`,
    current: '1.0-1',
    version: '1.0-2',
    level: 'stable',
  }));
  await page.route('**/api/system/updates', (route) =>
    route.fulfill({ json: { packages, running: null, manageable: true, checkedAt: null } }),
  );
});

When('I open the system updates and select every package', async ({ page }) => {
  await handleNotificationToasts(page);
  await openConsole(page);
  await page.getByTestId('header_menu_toggle').click();
  await page.getByTestId('app_menu_settings').click();
  await page.getByRole('button', { name: 'Aggiornamenti', exact: true }).click();
  await page.getByTestId('system_updates_all').click();
  await expect(page.getByTestId('system_updates_count')).toHaveText('40 di 40 selezionati');
  await expect(page.getByTestId('system_updates_apply')).toBeEnabled();
});

Then('only the rows of the package list scroll, below its header', async ({ page }) => {
  await page.getByTestId('system_packages_row_package-25').evaluate((row) => row.scrollIntoView());
  const list = await page
    .getByTestId('system_packages')
    .locator('th')
    .first()
    .evaluate((header) => {
      const table = header.closest('.common_table')!;
      return {
        gap: header.getBoundingClientRect().top - table.getBoundingClientRect().top,
        scrolled: table.scrollTop,
        bounded: table.clientHeight < table.scrollHeight,
      };
    });
  expect(Math.abs(list.gap)).toBeLessThan(1);
  expect(list.scrolled).toBeGreaterThan(0);
  expect(list.bounded).toBe(true);
});
