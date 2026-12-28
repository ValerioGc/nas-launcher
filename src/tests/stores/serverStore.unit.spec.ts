import { createPinia, setActivePinia } from 'pinia';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import { useServerStore } from '@/stores/serverStore';
import { request } from '@/api/client';

vi.mock('@/api/client', () => ({ request: vi.fn() }));

const reload = vi.fn();

const up = (started_at: number) => vi.mocked(request).mockResolvedValue({ started_at });
const down = () => vi.mocked(request).mockRejectedValue(new Error('down'));

beforeEach(() => {
  setActivePinia(createPinia());
  vi.useFakeTimers();
  vi.mocked(request).mockReset();
  reload.mockReset();
  vi.stubGlobal('location', { reload });
});

afterEach(() => {
  vi.useRealTimers();
  vi.unstubAllGlobals();
});

it('does not tell a short loss of the network', async () => {
  const server = useServerStore();
  up(1);
  await server.check();
  vi.mocked(request).mockRejectedValueOnce(new Error('down'));
  const checked = server.check();
  await vi.advanceTimersByTimeAsync(2000);
  await checked;
  expect(server.offline).toBe(false);
  expect(reload).not.toHaveBeenCalled();
});

it('tells a NAS that is off, once, and goes on by itself when the network comes back', async () => {
  const server = useServerStore();
  up(1);
  await server.check();
  down();
  const checked = server.check();
  await server.check();
  await vi.advanceTimersByTimeAsync(2000);
  expect(server.offline).toBe(true);
  const asked = vi.mocked(request).mock.calls.length;
  await vi.advanceTimersByTimeAsync(5000);
  expect(request).toHaveBeenCalledTimes(asked + 1);

  up(1);
  await vi.advanceTimersByTimeAsync(5000);
  await checked;
  expect(server.offline).toBe(false);
  expect(reload).not.toHaveBeenCalled();
});

it('loads the page again after a restart of the launcher', async () => {
  const server = useServerStore();
  up(1);
  await server.check();
  up(2);
  await server.check();
  expect(reload).toHaveBeenCalledOnce();
});

it('leaves a restart asked from the launcher to the window that waits for it', async () => {
  const server = useServerStore();
  up(1);
  await server.check();
  down();
  const checked = server.check();
  await vi.advanceTimersByTimeAsync(2000);
  server.awaited = true;
  await vi.advanceTimersByTimeAsync(5000);
  await checked;
  expect(server.offline).toBe(false);
  vi.mocked(request).mockClear();
  await server.check();
  expect(request).not.toHaveBeenCalled();

  server.awaited = false;
  await nextTick();
  up(2);
  await server.check();
  expect(reload).not.toHaveBeenCalled();
});
