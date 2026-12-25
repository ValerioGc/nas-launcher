import { onBeforeUnmount, onMounted, ref, type Ref } from 'vue';
import { request } from '@/api/client';
import { t } from '@/i18n';
import { failureMessage } from '@/utils/failureMessage';

export function useResource<T>(path: string | (() => string), initial: T) {
  const data = ref(initial) as Ref<T>;
  const loading = ref(false);
  const busy = ref(false);
  const error = ref('');
  let version = 0;

  async function load() {
    const current = ++version;
    loading.value = true;
    error.value = '';
    try {
      const result = await request<T>(typeof path === 'string' ? path : path());
      if (current === version) {
        data.value = result;
      }
    } catch {
      if (current === version) {
        error.value = t('requestFailed');
      }
    } finally {
      if (current === version) {
        loading.value = false;
      }
    }
  }

  /** `timeoutMs` serves the slow requests, such as joining a wireless network. */
  async function act(endpoint: string, method = 'POST', body?: unknown, timeoutMs?: number) {
    if (busy.value) {
      return false;
    }

    busy.value = true;
    error.value = '';

    try {
      await request(endpoint, {
        method,
        body: body === undefined ? undefined : JSON.stringify(body),
        ...(timeoutMs === undefined ? {} : { signal: AbortSignal.timeout(timeoutMs) }),
      });

      await load();
      return true;
    } catch (error_) {
      error.value = failureMessage(error_);
      return false;
    } finally {
      busy.value = false;
    }
  }

  onMounted(load);

  onBeforeUnmount(() => {
    version++;
  });

  return { data, loading, busy, error, load, act };
}
