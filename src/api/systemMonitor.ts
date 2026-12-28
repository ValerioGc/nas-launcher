import { request } from '@/api/client';
import { sourceLabel } from '@/apps/nas-notification-manager/text';
import type { components } from '@/types/api';
import type { SystemMonitorRequest } from '@/types/types';
import { taskDetail, taskName } from '@/widgets/tasks/taskText';

/** Process actions validated here, and telemetry forwarded for the older clients. */

/** The only application, and its widget, that reads and acts on the processes of the machine. */
export const SYSTEM_MONITOR = 'nas-system-monitor';

/** A service may take its time to restart, and the launcher waits for it. */
const RESTART_WAIT_MS = 120_000;

type Call = () => Promise<unknown>;

function record(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function whole(value: unknown, least: number): value is number {
  return typeof value === 'number' && Number.isSafeInteger(value) && value >= least;
}

function processAction(payload: unknown): Call | null {
  if (
    !record(payload) ||
    !whole(payload.id, 1) ||
    !whole(payload.started, 0) ||
    (payload.action !== 'terminate' && payload.action !== 'restart')
  ) {
    return null;
  }
  const { id, started, action } = payload;
  return () =>
    request(`/system/processes/${id}`, {
      method: 'POST',
      body: JSON.stringify({ action, started }),
      signal: AbortSignal.timeout(RESTART_WAIT_MS),
    });
}

/** The tracing with the names and the reasons in the language of the interface. */
async function performance() {
  const overview = await request<components['schemas']['Overview']>('/performance');
  return {
    ...overview,
    operations: overview.operations.map((operation) => {
      const task = { id: operation.task, name: operation.name, detail: operation.detail };
      return {
        ...operation,
        name: taskName(task),
        detail: taskDetail(task),
        sourceName: sourceLabel(operation.source),
      };
    }),
    alerts: overview.alerts.map((alert) => ({ ...alert, unitName: sourceLabel(alert.unit) })),
  };
}

const TRACED_UNIT = /^[\w@-]{1,64}$/;

function performanceUnit(payload: unknown): Call | null {
  if (
    !record(payload) ||
    typeof payload.unit !== 'string' ||
    !TRACED_UNIT.test(payload.unit) ||
    (payload.range !== 'day' && payload.range !== 'month')
  ) {
    return null;
  }
  const { unit, range } = payload;
  return () => request(`/performance/units/${encodeURIComponent(unit)}?range=${range}`);
}

function put(path: string, body: unknown): Call {
  return () => request(path, { method: 'PUT', body: JSON.stringify(body) });
}

function performanceSwitch(path: string, payload: unknown): Call | null {
  return record(payload) && typeof payload.enabled === 'boolean'
    ? put(path, { enabled: payload.enabled })
    : null;
}

export function monitorCall(type: SystemMonitorRequest, payload: unknown): Call | null {
  switch (type) {
    case 'system-telemetry':
      return () => request('/system/telemetry');
    case 'process-action':
      return processAction(payload);
    case 'performance':
      return performance;
    case 'performance-unit':
      return performanceUnit(payload);
    case 'performance-settings':
      return record(payload) ? put('/performance/settings', payload) : null;
    case 'performance-service':
      return performanceSwitch('/performance/service', payload);
    case 'performance-watchdog':
      return performanceSwitch('/performance/watchdog', payload);
    case 'performance-clear':
      return () => request('/performance/history', { method: 'DELETE' });
  }
}
