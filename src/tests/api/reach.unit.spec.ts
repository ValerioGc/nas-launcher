import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { reach, UNREACHABLE } from '@/api/reach';
import { setLocale } from '@/i18n';

const announced = vi.fn();

beforeEach(() => {
  setLocale('it');
  announced.mockReset();
  window.addEventListener(UNREACHABLE, announced);
});

afterEach(() => {
  window.removeEventListener(UNREACHABLE, announced);
  vi.unstubAllGlobals();
});

function failWith(reason: unknown) {
  vi.stubGlobal('fetch', vi.fn().mockRejectedValue(reason));
}

it('tells a NAS that does not answer in the language of the interface', async () => {
  failWith(new TypeError('Failed to fetch'));
  await expect(reach('/api/status')).rejects.toThrow('Server non raggiungibile.');
  setLocale('en');
  await expect(reach('/api/status')).rejects.toThrow('Server unreachable.');
  failWith(new DOMException('signal timed out', 'TimeoutError'));
  await expect(reach('/api/status')).rejects.toThrow('The server did not answer in time.');
  expect(announced).toHaveBeenCalledTimes(3);
});

it('leaves a request given up by its caller as it is', async () => {
  const reason = new DOMException('aborted', 'AbortError');
  failWith(reason);
  await expect(reach('/api/status')).rejects.toBe(reason);
  expect(announced).not.toHaveBeenCalled();
});

it('announces a gateway without its launcher, and no other answer', async () => {
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue({ status: 400 }));
  await reach('/api/status');
  expect(announced).not.toHaveBeenCalled();
  vi.stubGlobal('fetch', vi.fn().mockResolvedValue({ status: 502 }));
  expect((await reach('/api/status')).status).toBe(502);
  expect(announced).toHaveBeenCalledOnce();
});
