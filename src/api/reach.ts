import { t } from '@/i18n';

/** Announced when a request had no answer, so that `serverStore` checks the NAS at once. */
export const UNREACHABLE = 'nas:unreachable';

const GATEWAY_ERRORS = new Set([502, 503, 504]);

/** A `fetch` that fails with a text of the interface instead of the one of the browser. */
export async function reach(input: string | URL, init?: RequestInit): Promise<Response> {
  try {
    const response = await fetch(input, init);
    if (GATEWAY_ERRORS.has(response.status)) {
      window.dispatchEvent(new Event(UNREACHABLE));
    }
    return response;
  } catch (reason) {
    const name = (reason as { name?: string } | null)?.name;
    if (name === 'AbortError') {
      throw reason;
    }
    window.dispatchEvent(new Event(UNREACHABLE));
    throw new Error(t(name === 'TimeoutError' ? 'serverTimeout' : 'serverUnreachable'), {
      cause: reason,
    });
  }
}
