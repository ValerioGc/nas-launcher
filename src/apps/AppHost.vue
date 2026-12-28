<script setup lang="ts">

import { computed, inject, onBeforeUnmount, reactive, watch } from 'vue';
import { t } from '@/i18n';
import { useAppsStore } from '@/stores/appsStore';
import { useShellStore } from '@/stores/shellStore';
import { APP_BRIDGE, useAppBridge } from '@/composables/useAppBridge';
import { randomUuid } from '@/utils/randomUuid';

import CommonEmpty from '@/components/commons/CommonEmpty.vue';
import CommonSpinner from '@/components/commons/CommonSpinner.vue';

const apps = useAppsStore();
const shell = useShellStore();

// The main page shares its bridge with the widgets
const bridge = inject(APP_BRIDGE, null) ?? useAppBridge();
const picker = bridge.picker;
// Moving a frame in the page loads it again, so the order of the tabs is left out of here.
const hosted = computed(() =>
  [...shell.openApps].sort((left, right) => (left.id < right.id ? -1 : 1)),
);
const modal = computed(() => apps.apps.find((app) => app.id === shell.modalId));

const PROBE_MS = 8000;
const READY_FALLBACK_MS = 4000;

const loaded = reactive(new Set<string>());
const fallbacks = new Map<string, number>();
const unreachable = reactive(new Set<string>());
const reloads = reactive(new Map<string, number>());
const launchTokens = reactive(new Map<string, string>());

watch(
  () => shell.openApps.map((app) => app.id),
  (ids) => {
    for (const id of ids) {
      if (!launchTokens.has(id)) {
        launchTokens.set(id, randomUuid());
      }
    }
    for (const id of launchTokens.keys()) {
      if (!ids.includes(id)) {
        launchTokens.delete(id);
      }
    }
    for (const id of unreachable) {
      if (!ids.includes(id)) {
        unreachable.delete(id);
      }
    }
    for (const id of reloads.keys()) {
      if (!ids.includes(id)) {
        reloads.delete(id);
      }
    }
  },
  { immediate: true },
);

// A new launch token keeps the browser from showing the cached page of the previous version.
watch(
  () => shell.updating,
  (ids) => {
    for (const id of ids) {
      if (launchTokens.has(id)) {
        launchTokens.set(id, randomUuid());
      }
      unreachable.delete(id);
    }
  },
);

function forget(id: string) {
  window.clearTimeout(fallbacks.get(id));
  fallbacks.delete(id);
}

function attach(id: string, frame: HTMLIFrameElement | null) {
  bridge.attach(id, frame);
  if (!frame) {
    loaded.delete(id);
    forget(id);
  }
}

/** Whether the page of an application has shown up, so a later start leaves it as it is. */
function shown(id: string) {
  return bridge.ready.has(id) || loaded.has(id);
}

/** The cover hides the first paint until the application says it is ready. */
function covered(id: string) {
  if (shell.updating.includes(id)) {
    return true;
  }

  if (shell.startErrors[id] || unreachable.has(id)) {
    return false;
  }

  return !shown(id);
}

function mounted(id: string) {
  return (
    !shell.updating.includes(id) &&
    !shell.startErrors[id] &&
    (shown(id) || !shell.starting.includes(id))
  );
}

async function announce(id: string, url: string) {
  forget(id);
  fallbacks.set(
    id,
    window.setTimeout(() => loaded.add(id), READY_FALLBACK_MS),
  );

  bridge.announce(id);
  try {
    const answer = await fetch(url, { cache: 'no-store', signal: AbortSignal.timeout(PROBE_MS) });
    if (!answer.ok && shell.openApps.some((app) => app.id === id)) {
      unreachable.add(id);
    }
  } catch {
    if (shell.openApps.some((app) => app.id === id)) {
      unreachable.add(id);
    }
  }
}

function address(id: string, url: string) {
  const target = new URL(`${url}${shell.locations[id] ?? ''}`, window.location.origin);
  const root = document.documentElement;
  target.searchParams.set('launch', launchTokens.get(id) ?? '');
  target.searchParams.set('theme', root.dataset.theme === 'dark' ? 'dark' : 'light');
  target.searchParams.set('lang', root.lang === 'en' ? 'en' : 'it');
  return `${target.pathname}${target.search}${target.hash}`;
}

onBeforeUnmount(() => {
  for (const id of fallbacks.keys()) {
    forget(id);
  }
});

function retry(id: string) {
  unreachable.delete(id);
  reloads.set(id, (reloads.get(id) ?? 0) + 1);
}

</script>

<template>
  <div v-show="shell.activeId" class="app_host" data-testid="app_host">
    <div
      v-for="app in hosted"
      v-show="shell.activeId === app.id"
      :key="app.id"
      class="app_host_panel"
    >
      <component
        :is="app.entry.source.component"
        v-if="app.entry.source.kind === 'internal'"
        :key="app.id"
      />

      <template v-else>
        <div v-if="covered(app.id)" class="app_host_loading" :data-testid="`app_loading_${app.id}`">
          <CommonSpinner
            size="huge"
            centered
            compact
            :label="
              t(shell.updating.includes(app.id) ? 'appUpdating' : 'appOpening', { name: app.name })
            "
          />
        </div>

        <CommonEmpty
          v-if="shell.startErrors[app.id] && !shell.updating.includes(app.id)"
          class="app_host_unreachable"
          :title="t('appUnreachable')"
          :hint="shell.startErrors[app.id]"
          :testid="`app_start_error_${app.id}`"
        >
          <button type="button" @click="shell.start(app.id)">{{ t('retry') }}</button>
        </CommonEmpty>

        <CommonEmpty
          v-if="unreachable.has(app.id)"
          class="app_host_unreachable"
          :title="t('appUnreachable')"
          :hint="t('appUnreachableHint')"
          :testid="`app_unreachable_${app.id}`"
        >
          <button type="button" @click="retry(app.id)">{{ t('retry') }}</button>
        </CommonEmpty>

        <iframe
          v-if="mounted(app.id)"
          :key="`${reloads.get(app.id) ?? 0}${shell.locations[app.id] ?? ''}`"
          :ref="(element) => attach(app.id, element as HTMLIFrameElement | null)"
          :src="address(app.id, app.entry.source.url)"
          :title="app.name"
          class="app_frame"
          :data-testid="`app_frame_${app.id}`"
          referrerpolicy="no-referrer"
          @load="announce(app.id, address(app.id, app.entry.source.url))"
        ></iframe>
      </template>
    </div>
  </div>

  <component
    :is="modal.entry.source.component"
    v-if="modal?.entry.source.kind === 'internal'"
    :key="modal.id"
    :model-value="true"
    @update:model-value="shell.close(modal?.id)"
  />

  <dialog
    v-if="picker"
    open
    class="file_picker_overlay"
    aria-modal="true"
    :aria-label="t('filePicker')"
    data-testid="app_file_picker"
    @click.self="bridge.cancelPicker()"
    @keydown.esc="bridge.cancelPicker()"
  >
    <div class="file_picker_window">
      <iframe
        :ref="(element) => bridge.attachPicker(element as HTMLIFrameElement | null)"
        :src="picker.url"
        :title="t('filePicker')"
        referrerpolicy="no-referrer"
        @load="bridge.announcePicker()"
      ></iframe>
    </div>
  </dialog>
</template>

<style scoped lang="scss">

.app_host {
  position: absolute;
  inset: 0;

  // On a layer of its own, since a blurred parent would hold the fixed elements of the windows.
  :root[data-glass='true'] &::before {
    content: '';
    position: absolute;
    inset: 0;
    backdrop-filter: blur($glass_blur);
  }

  &_panel {
    @extend %full_wh;
    position: relative;
  }

  &_loading,
  &_unreachable {
    position: absolute;
    z-index: 1;
    inset: 0;
    background: var(--surface);
  }
}

.app_frame {
  @extend %full_wh;
  border: 0;
  background: transparent;
  // Browsers paint an opaque canvas behind a page whose scheme differs from the one of its frame.
  color-scheme: normal;
}

.file_picker_overlay {
  position: fixed;
  z-index: 100;
  inset: 0;
  width: auto;
  max-width: none;
  height: auto;
  max-height: none;
  margin: 0;
  border: 0;
  color: inherit;
  display: grid;
  place-items: center;
  padding: 24px;
  background: rgb(0 0 0 / 55%);
}

.file_picker_window {
  display: flex;
  flex-direction: column;
  width: min(900px, 100%);
  height: min(700px, 100%);
  overflow: hidden;
  border-radius: 14px;
  background: var(--surface);
  box-shadow: var(--shadow);

  iframe {
    flex: 1;
    width: 100%;
    border: 0;
    color-scheme: normal;
  }
}

</style>
