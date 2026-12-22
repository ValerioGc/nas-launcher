import { request, requestText } from '@/api/client';
import { record } from '@/api/securityDevices';
import type { CipherRequest } from '@/types/types';

type Call = () => Promise<unknown>;

/** Key derivation and machine changes take longer than an ordinary request. */
const SLOW = 120000;
const MAX_SECRET = 1024;
/** A rule key as the engine names it, lowercase letters, digits and `-`. */
const RULE_KEY = /^[a-z0-9][a-z0-9-]{0,58}$/;

function secret(value: unknown): value is string {
  return typeof value === 'string' && value.length > 0 && value.length <= MAX_SECRET;
}

function ruleKey(value: unknown): value is string {
  return typeof value === 'string' && RULE_KEY.test(value);
}

function slow(method: string, body?: unknown): RequestInit {
  return {
    method,
    body: body === undefined ? undefined : JSON.stringify(body),
    signal: AbortSignal.timeout(SLOW),
  };
}

function withPassword(path: string) {
  return (payload: unknown): Call | null =>
    record(payload) && secret(payload.password)
      ? () => request(path, slow('POST', { password: payload.password }))
      : null;
}

function withWords(path: string, text = false) {
  return (payload: unknown): Call | null => {
    if (!record(payload) || !secret(payload.words)) {
      return null;
    }
    const options = slow('POST', { words: payload.words });
    return text ? () => requestText(path, options) : () => request(path, options);
  };
}

/**
 * What the security center may ask of the encryption engine. The engine checks the passwords and
 * the words, the launcher only refuses what cannot be one.
 */
export const CIPHER_CALLS: Record<CipherRequest, (payload: unknown) => Call | null> = {
  'cipher-status': () => () => request('/cipher'),
  'cipher-install': () => () => request('/cipher/install', { method: 'POST' }),
  'cipher-enable': (payload) =>
    record(payload) && typeof payload.enabled === 'boolean'
      ? () => request('/cipher/enabled', slow('POST', { enabled: payload.enabled }))
      : null,
  'cipher-remove': () => () => request('/cipher/remove', slow('POST')),
  'cipher-activate': withPassword('/cipher/activate'),
  'cipher-check-recovery': withWords('/cipher/recovery/check'),
  'cipher-recovery-key-file': withWords('/cipher/recovery/key-file', true),
  'cipher-key-file': () => () => requestText('/cipher/keys/default/key-file'),
  'cipher-change-password': (payload) =>
    record(payload) && secret(payload.current) && secret(payload.new)
      ? () =>
          request(
            '/cipher/keys/default/password',
            slow('POST', { current: payload.current, new: payload.new }),
          )
      : null,
  'cipher-rule-keys': () => () => request('/cipher/rules'),
  'cipher-remove-rule-key': (payload) =>
    record(payload) && ruleKey(payload.key) && secret(payload.password)
      ? () =>
          request(`/cipher/rules/${payload.key}`, slow('DELETE', { password: payload.password }))
      : null,
};

/** Forgets the passwords the engine remembers, at the end of a session. Never fails. */
export async function forgetCipherPasswords(): Promise<void> {
  await request('/cipher/remembered', { method: 'DELETE' }).catch(() => undefined);
}
