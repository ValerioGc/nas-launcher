import { defineStore } from 'pinia';
import { computed, ref, watch } from 'vue';
import { useAppsStore } from '@/stores/appsStore';
import { request } from '@/api/client';
import { failureMessage } from '@/utils/failureMessage';

const SESSION_KEY = 'nas-shell-open-apps-v1';

interface SavedShell {
  openedIds: string[];
  activeId: string | null;
}

function readSavedShell(): SavedShell {
  try {
    const saved: unknown = JSON.parse(sessionStorage.getItem(SESSION_KEY) ?? 'null');
    if (!saved || typeof saved !== 'object') {
      return { openedIds: [], activeId: null };
    }

    const record = saved as Record<string, unknown>;
    const openedIds = Array.isArray(record.openedIds)
      ? [...new Set(record.openedIds.filter((id): id is string => typeof id === 'string'))]
      : [];

    const activeId = typeof record.activeId === 'string' ? record.activeId : null;

    return { openedIds, activeId: openedIds.includes(activeId ?? '') ? activeId : null };
  } catch {
    sessionStorage.removeItem(SESSION_KEY);
    return { openedIds: [], activeId: null };
  }
}

/** Open applications, the active one and the desktop, from the registry of `appsStore`. */
export const useShellStore = defineStore('shell', () => {
  const appsStore = useAppsStore();
  const saved = readSavedShell();
  const openedIds = ref<string[]>(saved.openedIds);
  const activeId = ref<string | null>(saved.activeId);
  const modalId = ref<string | null>(null);
  const launchQuery = ref('');
  const locations = ref<Record<string, string>>({});
  const starting = ref<string[]>([]);
  const closing = ref<string[]>([]);
  const updating = ref<string[]>([]);
  const startErrors = ref<Record<string, string>>({});
  const closeError = ref('');
  const failedCloseId = ref<string | null>(null);
  const starts = new Map<string, Promise<void>>();
  const closes = new Map<string, Promise<void>>();
  let restoring = openedIds.value.length > 0;
  /** The applications in the order they were shown, for the back and forward buttons. */
  let visits = openedIds.value.filter((id) => id !== activeId.value);
  if (activeId.value) {
    visits.push(activeId.value);
  }
  let visit = visits.length - 1;

  const openApps = computed(() =>
    openedIds.value.flatMap((id) => appsStore.apps.filter((app) => app.id === id)),
  );

  const openApp = computed(
    () => appsStore.apps.find((app) => app.id === (modalId.value ?? activeId.value)) ?? null,
  );

  watch(
    () => appsStore.apps.map((app) => app.id),
    (ids) => {
      openedIds.value = openedIds.value.filter((id) => ids.includes(id));
      if (!openedIds.value.includes(activeId.value ?? '')) {
        activeId.value = openedIds.value.at(-1) ?? null;
      }
      if (restoring) {
        restoring = false;
        for (const id of openedIds.value) {
          const app = appsStore.apps.find((item) => item.id === id);
          if (app?.entry.source.kind === 'external') {
            void start(id);
          }
        }
      }
    },
  );

  watch(
    [openedIds, activeId],
    ([ids, active]) => {
      sessionStorage.setItem(SESSION_KEY, JSON.stringify({ openedIds: ids, activeId: active }));
    },
    { deep: true },
  );

  watch(
    activeId,
    (id) => {
      if (id && id !== visits[visit]) {
        visits = [...visits.slice(0, visit + 1), id];
        visit = visits.length - 1;
      }
    },
    { flush: 'sync' },
  );

  /** Shows the open application visited before or after the current one, if there is one. */
  function travel(step: -1 | 1) {
    const current = visits[visit];
    if (step === -1 && !activeId.value && current && openedIds.value.includes(current)) {
      open(current);
      return;
    }
    for (let index = visit + step; index >= 0 && index < visits.length; index += step) {
      const id = visits[index];
      if (id && id !== activeId.value && openedIds.value.includes(id)) {
        visit = index;
        open(id);
        return;
      }
    }
  }

  /** The launcher answers at once when the process already runs. */
  function start(id: string) {
    if (updating.value.includes(id)) {
      return Promise.resolve();
    }
    const pending = starts.get(id);
    if (pending) {
      return pending;
    }
    starting.value = [...starting.value, id];
    delete startErrors.value[id];
    const task = request(`/apps/${encodeURIComponent(id)}/start`, {
      method: 'POST',
      signal: AbortSignal.timeout(35000),
    })
      .then(() => {
        delete startErrors.value[id];
      })
      .catch((reason: unknown) => {
        startErrors.value[id] = failureMessage(reason);
      })
      .finally(() => {
        starting.value = starting.value.filter((item) => item !== id);
        starts.delete(id);
      });
    starts.set(id, task);
    return task;
  }

  /** Their pages close until the update ends, then the open ones start again on the new version. */
  function setUpdating(ids: string[]) {
    const ended = updating.value.filter((id) => !ids.includes(id));
    updating.value = ids;
    for (const id of ended) {
      if (openedIds.value.includes(id)) {
        void start(id);
      }
    }
  }

  /**
   * A modal application takes the foreground without becoming a tab. `options` holds a search
   * query, or the query string of the page an external one opens on.
   */
  function open(id: string, options: { query?: string; location?: string } = {}) {
    const app = appsStore.apps.find((item) => item.id === id);
    if (!app) {
      return;
    }
    const stopping = closes.get(id);
    if (stopping) {
      void stopping.then(() => open(id, options));
      return;
    }
    // Cleared first, so an open application sees again the query it was last opened with.
    launchQuery.value = '';
    launchQuery.value = options.query ?? '';
    if (options.location !== undefined) {
      locations.value = { ...locations.value, [id]: options.location };
    }
    if (app.entry.presentation === 'modal') {
      modalId.value = id;
      return;
    }
    modalId.value = null;
    const firstOpen = !openedIds.value.includes(id);
    if (firstOpen) {
      openedIds.value.push(id);
    }
    activeId.value = id;
    if (app.entry.source.kind === 'external' && (firstOpen || startErrors.value[id])) {
      void start(id);
    }
  }

  /** Closing the active tab moves to the one on its left. */
  async function close(id = modalId.value ?? activeId.value) {
    if (id === modalId.value) {
      modalId.value = null;
      launchQuery.value = '';
      return;
    }

    if (!id || !openedIds.value.includes(id)) {
      return;
    }
    const app = appsStore.apps.find((item) => item.id === id);
    if (app?.entry.source.kind === 'external') {
      const pending = closes.get(id);
      if (pending) {
        return pending;
      }
      closing.value = [...closing.value, id];
      closeError.value = '';
      failedCloseId.value = null;
      const task = (async () => {
        await starts.get(id);
        try {
          await request(`/apps/${encodeURIComponent(id)}/close`, {
            method: 'POST',
            signal: AbortSignal.timeout(35000),
          });
          remove(id);
        } catch (reason) {
          closeError.value = failureMessage(reason);
          failedCloseId.value = id;
        } finally {
          closing.value = closing.value.filter((item) => item !== id);
          closes.delete(id);
        }
      })();
      closes.set(id, task);
      return task;
    }
    remove(id);
  }

  function remove(id: string) {
    if (id === modalId.value) {
      modalId.value = null;
      launchQuery.value = '';
    }
    const index = openedIds.value.indexOf(id);
    openedIds.value = openedIds.value.filter((openId) => openId !== id);
    locations.value = Object.fromEntries(
      Object.entries(locations.value).filter(([appId]) => appId !== id),
    );
    if (id === activeId.value) {
      activeId.value = openedIds.value[Math.max(0, index - 1)] ?? null;
    }
    delete startErrors.value[id];
  }

  function reorder(ids: string[]) {
    openedIds.value = [
      ...ids.filter((id) => openedIds.value.includes(id)),
      ...openedIds.value.filter((id) => !ids.includes(id)),
    ];
  }

  function showDesktop() {
    activeId.value = null;
    modalId.value = null;
  }

  async function endSession() {
    openedIds.value = [];
    activeId.value = null;
    modalId.value = null;
    launchQuery.value = '';
    locations.value = {};
    startErrors.value = {};
    restoring = false;
    visits = [];
    visit = -1;
    sessionStorage.removeItem(SESSION_KEY);
    await request('/apps/close', { method: 'POST', signal: AbortSignal.timeout(35000) }).catch(
      () => {},
    );
  }

  return {
    activeId,
    modalId,
    launchQuery,
    locations,
    starting,
    closing,
    updating,
    startErrors,
    closeError,
    failedCloseId,
    openApp,
    openApps,
    open,
    start,
    setUpdating,
    close,
    remove,
    reorder,
    showDesktop,
    travel,
    endSession,
  };
});
