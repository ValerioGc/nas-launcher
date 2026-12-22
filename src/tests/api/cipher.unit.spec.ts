import { beforeEach, expect, it, vi } from 'vitest';
import { accessCall } from '@/api/access';
import { CIPHER_CALLS, forgetCipherPasswords } from '@/api/cipher';
import { request, requestText } from '@/api/client';

vi.mock('@/api/client', () => ({ request: vi.fn(), requestText: vi.fn() }));

beforeEach(() => {
  vi.mocked(request).mockReset();
  vi.mocked(requestText).mockReset();
});

const slow = (body?: unknown) =>
  expect.objectContaining({
    method: 'POST',
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: expect.any(AbortSignal),
  });

it('reaches the engine for the security center through the access calls', async () => {
  await accessCall('cipher-status', undefined)?.();
  await accessCall('cipher-install', undefined)?.();
  await accessCall('cipher-enable', { enabled: false })?.();
  await accessCall('cipher-remove', undefined)?.();

  expect(request).toHaveBeenCalledWith('/cipher');
  expect(request).toHaveBeenCalledWith('/cipher/install', { method: 'POST' });
  expect(request).toHaveBeenCalledWith('/cipher/enabled', slow({ enabled: false }));
  expect(request).toHaveBeenCalledWith('/cipher/remove', slow());
});

it('passes on passwords and words, and only them', async () => {
  const password = 'a password long enough';
  const words = Array.from({ length: 24 }, () => 'abandon').join(' ');
  await CIPHER_CALLS['cipher-activate']({ password, extra: true })?.();
  await CIPHER_CALLS['cipher-check-recovery']({ words })?.();
  await CIPHER_CALLS['cipher-change-password']({ current: password, new: `${password}!` })?.();

  expect(request).toHaveBeenCalledWith('/cipher/activate', slow({ password }));
  expect(request).toHaveBeenCalledWith('/cipher/recovery/check', slow({ words }));
  expect(request).toHaveBeenCalledWith(
    '/cipher/keys/default/password',
    slow({ current: password, new: `${password}!` }),
  );
});

it('lists the keys of the rules and removes one with its password', async () => {
  const password = 'a password long enough';
  await CIPHER_CALLS['cipher-rule-keys'](undefined)?.();
  await CIPHER_CALLS['cipher-remove-rule-key']({ key: 'nas-backup-manager-b1', password })?.();

  expect(request).toHaveBeenCalledWith('/cipher/rules');
  expect(request).toHaveBeenCalledWith(
    '/cipher/rules/nas-backup-manager-b1',
    expect.objectContaining({ method: 'DELETE', body: JSON.stringify({ password }) }),
  );
});

it('reads the key files as text', async () => {
  vi.mocked(requestText).mockResolvedValue('-----BEGIN PGP PRIVATE KEY BLOCK-----');
  await expect(CIPHER_CALLS['cipher-key-file'](undefined)?.()).resolves.toContain('PGP');
  await CIPHER_CALLS['cipher-recovery-key-file']({ words: 'one two' })?.();

  expect(requestText).toHaveBeenCalledWith('/cipher/keys/default/key-file');
  expect(requestText).toHaveBeenCalledWith('/cipher/recovery/key-file', slow({ words: 'one two' }));
  expect(request).not.toHaveBeenCalled();
});

it.each([
  ['cipher-enable', { enabled: 'yes' }],
  ['cipher-activate', { password: '' }],
  ['cipher-activate', { password: 'x'.repeat(1025) }],
  ['cipher-activate', undefined],
  ['cipher-check-recovery', { words: 24 }],
  ['cipher-recovery-key-file', {}],
  ['cipher-change-password', { current: 'a password long enough' }],
  ['cipher-remove-rule-key', { key: '../status', password: 'a password long enough' }],
  ['cipher-remove-rule-key', { key: 'nas-backup-manager-b1' }],
] as const)('refuses %s with %j', (type, payload) => {
  expect(CIPHER_CALLS[type](payload)).toBeNull();
});

it('forgets the remembered passwords and never fails the logout', async () => {
  vi.mocked(request).mockRejectedValue(new Error('the encryption engine is not answering'));
  await expect(forgetCipherPasswords()).resolves.toBeUndefined();
  expect(request).toHaveBeenCalledWith('/cipher/remembered', { method: 'DELETE' });
});
