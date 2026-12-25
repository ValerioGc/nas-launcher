import { request } from '@/api/client';
import type { DiskPayload, DiskRequest } from '@/types/types';

/**
 * What the disk manager may ask about the disks through the shell. It lists them, ejects an
 * external one, mounts a data volume, marks one as not removable, formats a data disk and opens,
 * closes and keys an encrypted volume. It also connects the network and cloud disks.
 * The application never reaches the launcher itself, and what it sends is checked here again
 * before anything is asked.
 */

const DEVICE = /^[\w-]{1,64}$/;
const UUID = /^[\dA-Za-z-]{1,64}$/;
/** The launcher waits for the root unit, which unmounts and detaches the disk. */
const EJECT_WAIT_MS = 130_000;
/** The launcher waits for the discovery of the volumes and lists the disks again. */
const MOUNT_WAIT_MS = 130_000;
/** A format partitions the disk and makes its filesystem, a lock waits for the unmounts. */
const CRYPT_WAIT_MS = 16 * 60 * 1000;
const NETWORK_OPERATIONS = new Set([
  'networkSave',
  'networkTest',
  'networkConnect',
  'networkDisconnect',
  'networkForget',
]);
const CLOUD_OPERATIONS = new Set([
  'cloudConnect',
  'cloudReconnect',
  'cloudCancel',
  'cloudChange',
  'cloudForget',
]);
const CLOUD_DISK = /^c-[\da-f]{12}$/;
/** The fields that travel only over an encrypted connection. */
const SECRETS = ['password', 'current', 'clientSecret'];
const CRYPT_OPERATIONS = new Set([
  'format',
  'unlock',
  'lock',
  'automatic',
  'password',
  'recovery',
  'header',
]);

type Call = () => Promise<unknown>;

/** Follows the work of a disk until it is done, failed, or fifteen minutes have passed. */
export async function waitForTask(taskId: string) {
  const deadline = Date.now() + 15 * 60 * 1000;
  while (Date.now() < deadline) {
    const task = await request<{ state: string; detail: string }>(
      `/tasks/${encodeURIComponent(taskId)}`,
    );
    if (task.state === 'done') {
      return;
    }
    if (task.state === 'failed' || task.state === 'cancelled') {
      throw new Error(task.detail || 'Disk operation failed');
    }
    await new Promise((resolve) => globalThis.setTimeout(resolve, 500));
  }
  throw new Error('Disk operation timed out');
}

/** A password travels only on HTTPS, or on the machine itself (its monitor). */
function secure(): boolean {
  const page = globalThis.location;
  return page.protocol === 'https:' || ['localhost', '127.0.0.1', '[::1]'].includes(page.hostname);
}

/** A request with secrets for the root helper: one of `operations`, flat, its passwords only on
 * a secure page. */
function withSecrets(operations: Set<string>, path: string) {
  return ({ request: body }: DiskPayload): Call | null => {
    if (!body || typeof body !== 'object' || Array.isArray(body)) {
      return null;
    }
    const fields = body as Record<string, unknown>;
    const flat = Object.values(fields).every(
      (value) =>
        value === null ||
        value === undefined ||
        ['string', 'boolean', 'number'].includes(typeof value),
    );
    if (typeof fields.op !== 'string' || !operations.has(fields.op) || !flat) {
      return null;
    }
    if (SECRETS.some((key) => typeof fields[key] === 'string') && !secure()) {
      return () => Promise.reject(new Error('Open the NAS over HTTPS to type a disk password'));
    }
    return async () => {
      const answer = await request<{ taskId?: string }>(path, {
        method: 'POST',
        body: JSON.stringify(fields),
        signal: AbortSignal.timeout(CRYPT_WAIT_MS),
      });
      if (answer.taskId) {
        await waitForTask(answer.taskId);
      }
      return answer;
    };
  };
}

function inventory({ kind }: DiskPayload): Call | null {
  return kind === 'local' || kind === 'external'
    ? () => request<unknown[]>(`/storage/disks?kind=${kind}`)
    : null;
}

/** A request about one device, which the launcher waits for up to `waitMs`. */
function onDevice(path: string, waitMs: number) {
  return ({ device }: DiskPayload): Call | null =>
    typeof device === 'string' && DEVICE.test(device)
      ? () =>
          request(path, {
            method: 'POST',
            body: JSON.stringify({ device }),
            signal: AbortSignal.timeout(waitMs),
          })
      : null;
}

function lock({ uuid, locked }: DiskPayload): Call | null {
  return typeof uuid === 'string' && UUID.test(uuid) && typeof locked === 'boolean'
    ? () =>
        request<string[]>('/storage/locks', {
          method: 'POST',
          body: JSON.stringify({ uuid, locked }),
        })
    : null;
}

function cloudUsage({ id }: DiskPayload): Call | null {
  return typeof id === 'string' && CLOUD_DISK.test(id)
    ? () => request<unknown>(`/storage/cloud/${id}/usage`)
    : null;
}

const CALLS: Record<DiskRequest, (payload: DiskPayload) => Call | null> = {
  'disk-inventory': inventory,
  'disk-encryption': () => () => request<boolean>('/storage/encryption'),
  'disk-security': () => () => request<unknown>('/storage/security'),
  'disk-crypt': withSecrets(CRYPT_OPERATIONS, '/storage/encryption'),
  'smb-disks': () => () => request<unknown>('/storage/network'),
  'smb-disk': withSecrets(NETWORK_OPERATIONS, '/storage/network'),
  'cloud-disks': () => () => request<unknown>('/storage/cloud'),
  'cloud-disk': withSecrets(CLOUD_OPERATIONS, '/storage/cloud'),
  'cloud-usage': cloudUsage,
  'eject-disk': onDevice('/storage/disks/eject', EJECT_WAIT_MS),
  'mount-disk': onDevice('/storage/disks/mount', MOUNT_WAIT_MS),
  'disk-locks': () => () => request<string[]>('/storage/locks'),
  'lock-disk': lock,
};

/** The call for a request of the disk manager, or nothing when what it sent is not valid. */
export function diskCall(type: DiskRequest, payload: DiskPayload): Call | null {
  return Object.hasOwn(CALLS, type) ? CALLS[type](payload) : null;
}
