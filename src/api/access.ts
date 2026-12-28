import { request } from '@/api/client';
import { ANTIVIRUS_CALLS } from '@/api/antivirus';
import { CIPHER_CALLS } from '@/api/cipher';
import {
  CONFIRMATION_HEADER,
  confirmPassword,
  saveSignInPolicy,
  signInPolicy,
} from '@/api/gateway';
import { CERTIFICATE_CALLS } from '@/api/securityCertificates';
import { DEVICE_CALLS, password } from '@/api/securityDevices';
import type { AppNotification } from '@/apps/nas-notification-manager/types';
import type { AccessRequest, RefusedSignIn } from '@/types/types';

/**
 * Access requests of the security center, checked here and sent with the session of the console.
 */

const RULE_ID = /^\d{1,20}$/;
const TEXT_LIMIT = 64;
/** The first activation of SSH installs a Debian package. */
const SSH_TIMEOUT = 630000;

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function text(value: unknown): value is string {
  return typeof value === 'string' && value.length <= TEXT_LIMIT;
}

function count(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 0;
}

async function refusedSignIns(): Promise<RefusedSignIn[]> {
  const notifications = await request<AppNotification[]>('/notifications?limit=500');
  return notifications
    .filter((notification) => notification.key === 'signInRefused')
    .map((notification) => ({
      id: notification.id,
      at: notification.at,
      from: notification.params?.from ?? '',
      field: notification.params?.field ?? '',
    }));
}

type Call = () => Promise<unknown>;

function saveSettings(payload: unknown): Call | null {
  if (!record(payload) || typeof payload.notifyFailures !== 'boolean') {
    return null;
  }
  const body = JSON.stringify({ notifyFailures: payload.notifyFailures });
  return () => request('/settings/access', { method: 'PUT', body });
}

function saveSwitch(path: string) {
  return (payload: unknown): Call | null => {
    if (!record(payload) || typeof payload.enabled !== 'boolean') {
      return null;
    }
    const body = JSON.stringify({ enabled: payload.enabled });
    return () => request(path, { method: 'PUT', body });
  };
}

function sshChange(method: string, body: unknown, headers?: Record<string, string>): RequestInit {
  return {
    method,
    body: JSON.stringify(body),
    headers,
    signal: AbortSignal.timeout(SSH_TIMEOUT),
  };
}

function enableSsh(payload: unknown): Call | null {
  if (!record(payload) || typeof payload.keysOnly !== 'boolean' || !password(payload.password)) {
    return null;
  }
  const { keysOnly, password: given } = payload;
  return async () => {
    const code = await confirmPassword(given);
    return request(
      '/settings/ssh',
      sshChange('PUT', { keysOnly }, { [CONFIRMATION_HEADER]: code }),
    );
  };
}

function addRule(payload: unknown): Call | null {
  if (
    !record(payload) ||
    (payload.kind !== 'ip' && payload.kind !== 'range') ||
    !text(payload.value) ||
    !text(payload.label)
  ) {
    return null;
  }
  const body = JSON.stringify({ kind: payload.kind, value: payload.value, label: payload.label });
  return () => request('/access/rules', { method: 'POST', body });
}

function removeRule(payload: unknown): Call | null {
  if (!record(payload) || typeof payload.id !== 'string' || !RULE_ID.test(payload.id)) {
    return null;
  }
  const id = payload.id;
  return () => request(`/access/rules/${id}`, { method: 'DELETE' });
}

function savePolicy(payload: unknown): Call | null {
  if (
    !record(payload) ||
    typeof payload.enabled !== 'boolean' ||
    !count(payload.attempts) ||
    !count(payload.lockMinutes)
  ) {
    return null;
  }
  const policy = {
    enabled: payload.enabled,
    attempts: payload.attempts,
    lockMinutes: payload.lockMinutes,
  };
  return () => saveSignInPolicy(policy);
}

const CALLS: Record<AccessRequest, (payload: unknown) => Call | null> = {
  'access-settings': () => () => request('/settings/access'),
  'discovery-settings': () => () => request('/settings/discovery'),
  'discovery-status': () => () => request('/settings/discovery/status'),
  'ssh-status': () => () => request('/settings/ssh', { signal: AbortSignal.timeout(30000) }),
  'enable-ssh': enableSsh,
  'disable-ssh': () => () => request('/settings/ssh/off', sshChange('POST', {})),
  'access-rules': () => () => request('/access/rules'),
  'sign-in-policy': () => () => signInPolicy(),
  'refused-sign-ins': () => refusedSignIns,
  'save-access-settings': saveSettings,
  'save-discovery-settings': saveSwitch('/settings/discovery'),
  'access-restriction': () => () => request('/access/restriction'),
  'save-access-restriction': saveSwitch('/access/restriction'),
  'add-access-rule': addRule,
  'remove-access-rule': removeRule,
  'save-sign-in-policy': savePolicy,
  ...DEVICE_CALLS,
  ...CERTIFICATE_CALLS,
  ...ANTIVIRUS_CALLS,
  ...CIPHER_CALLS,
};

/** Null for a request the launcher does not take, which gets no answer. */
export function accessCall(type: AccessRequest, payload: unknown): Call | null {
  return Object.hasOwn(CALLS, type) ? CALLS[type](payload) : null;
}
