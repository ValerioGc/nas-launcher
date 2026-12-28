import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, expect, it, vi } from 'vitest';
import { request } from '@/api/client';
import { monitorCall } from '@/api/systemMonitor';
import { setLocale } from '@/i18n';

vi.mock('@/api/client', () => ({ request: vi.fn() }));

beforeEach(() => {
  setLocale('it');
  setActivePinia(createPinia());
  vi.mocked(request).mockReset().mockResolvedValue({ operations: [], alerts: [] });
});

it('reads the telemetry and acts on a process only with a complete request', async () => {
  await monitorCall('system-telemetry', undefined)?.();
  expect(request).toHaveBeenCalledWith('/system/telemetry');

  expect(monitorCall('process-action', { id: 0, started: 1, action: 'restart' })).toBeNull();
  expect(monitorCall('process-action', { id: 4, started: 1, action: 'kill' })).toBeNull();
  await monitorCall('process-action', { id: 4, started: 9, action: 'restart' })?.();
  expect(request).toHaveBeenCalledWith(
    '/system/processes/4',
    expect.objectContaining({ method: 'POST', body: '{"action":"restart","started":9}' }),
  );
});

it('reads the performance overview and the history of a traced unit', async () => {
  await monitorCall('performance', undefined)?.();
  await monitorCall('performance-unit', { unit: 'syncthing@nas', range: 'month' })?.();

  expect(request).toHaveBeenCalledWith('/performance');
  expect(request).toHaveBeenCalledWith('/performance/units/syncthing%40nas?range=month');
  for (const payload of [
    undefined,
    { unit: '../etc', range: 'day' },
    { unit: 'a'.repeat(65), range: 'day' },
    { unit: 'machine', range: 'year' },
  ]) {
    expect(monitorCall('performance-unit', payload)).toBeNull();
  }
});

it('gives the performance the names of the applications and the reasons in its language', async () => {
  vi.mocked(request).mockResolvedValueOnce({
    available: true,
    operations: [
      {
        task: 'antivirus-scan',
        source: 'nas-antivirus',
        name: 'Antivirus scan',
        detail: 'interrupted',
      },
      { task: 'install-1', source: 'nas-app-manager', name: 'Email', detail: '' },
    ],
    alerts: [{ id: 1, unit: 'nas-app-manager' }],
  });
  const overview = (await monitorCall('performance', undefined)?.()) as {
    operations: { name: string; detail: string; sourceName: string }[];
    alerts: { unitName: string }[];
  };
  expect(overview.operations[0]?.name).not.toBe('Antivirus scan');
  expect(overview.operations[0]?.detail).not.toBe('interrupted');
  expect(overview.operations[1]).toMatchObject({
    name: 'Email',
    detail: '',
    sourceName: 'Gestore applicazioni',
  });
  expect(overview.alerts[0]?.unitName).toBe('Gestore applicazioni');
});

it('saves the settings, turns the tracing and the watchdog on or off, and clears the history', async () => {
  const settings = { notify: true };
  await monitorCall('performance-settings', settings)?.();
  await monitorCall('performance-service', { enabled: true, extra: 1 })?.();
  await monitorCall('performance-watchdog', { enabled: false })?.();
  await monitorCall('performance-clear', undefined)?.();

  expect(request).toHaveBeenCalledWith('/performance/settings', {
    method: 'PUT',
    body: JSON.stringify(settings),
  });
  expect(request).toHaveBeenCalledWith('/performance/service', {
    method: 'PUT',
    body: '{"enabled":true}',
  });
  expect(request).toHaveBeenCalledWith('/performance/watchdog', {
    method: 'PUT',
    body: '{"enabled":false}',
  });
  expect(request).toHaveBeenCalledWith('/performance/history', { method: 'DELETE' });

  expect(monitorCall('performance-settings', [])).toBeNull();
  expect(monitorCall('performance-service', { enabled: 'yes' })).toBeNull();
  expect(monitorCall('performance-watchdog', null)).toBeNull();
});
