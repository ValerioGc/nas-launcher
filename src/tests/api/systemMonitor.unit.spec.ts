import { beforeEach, expect, it, vi } from 'vitest';
import { request } from '@/api/client';
import { monitorCall } from '@/api/systemMonitor';

vi.mock('@/api/client', () => ({ request: vi.fn() }));

beforeEach(() => {
  vi.mocked(request).mockReset();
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
