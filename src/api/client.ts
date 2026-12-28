import { reach } from '@/api/reach';
import { t } from '@/i18n';

async function send(path: string, options: RequestInit): Promise<Response> {
  const response = await reach(`/api${path}`, {
    ...options,
    headers: { 'Content-Type': 'application/json', ...options.headers },
    signal: options.signal ?? AbortSignal.timeout(10000),
  });

  if (!response.ok) {
    if (response.status === 401 && window.location.pathname !== '/login') {
      window.location.assign('/login');
    }
    const body: unknown = await response.json().catch(() => null);
    const reason =
      typeof body === 'object' && body !== null && 'error' in body && typeof body.error === 'string'
        ? body.error
        : '';

    throw new Error(reason || t('requestFailed'));
  }

  if (options.method && options.method !== 'GET') {
    window.dispatchEvent(new CustomEvent('nas:mutation', { detail: path }));
  }
  return response;
}

/**
 * Gives up after 10 seconds unless the caller passes its own signal, and announces every change as
 * a `nas:mutation` event.
 */
export async function request<T>(path: string, options: RequestInit = {}): Promise<T> {
  const response = await send(path, options);
  const result = response.status === 204 ? undefined : await response.json();

  return result as T;
}

export async function requestText(path: string, options: RequestInit = {}): Promise<string> {
  return (await send(path, options)).text();
}
