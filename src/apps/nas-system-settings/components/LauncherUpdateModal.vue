<script setup lang="ts">

import { computed, onBeforeUnmount, ref, watch } from 'vue';
import { t } from '@/i18n';
import { request } from '@/api/client';
import { logout } from '@/api/gateway';
import { usePolling } from '@/composables/usePolling';
import { useServerStore } from '@/stores/serverStore';
import { useShellStore } from '@/stores/shellStore';
import type { ComponentUpdate, NasUpdates } from '../types/update';
import type { UserTask } from '@/types/widgets/tasks';

import AlertBanner from '@/components/alerts/AlertBanner.vue';
import CommonModal from '@/components/commons/CommonModal.vue';
import ProgressBar from '@/components/alerts/ProgressBar.vue';
import NasComponentVersions from './NasComponentVersions.vue';
import { failureMessage } from '@/utils/failureMessage';
import { localizedReason } from '@/utils/localizedReason';

interface Props {
  components: ComponentUpdate[];
}

const props = defineProps<Props>();

const open = defineModel<boolean>({ required: true });

const POLL_MS = 2000;
/** Answers of a NAS at rest on the old versions after which the update counts as refused. */
const IDLE_LIMIT = 15;

type Phase = 'confirm' | 'progress' | 'restarting' | 'failed' | 'done';

const phase = ref<Phase>('confirm');
const task = ref<UserTask | null>(null);
const failure = ref('');
let wentDown = false;
let handedOver = false;
let asking = false;
let idle = 0;

/** The encryption engine updates on its own, without restarting the NAS or closing the session. */
const engineOnly = computed(() => props.components.every((item) => item.component === 'cipher'));
const working = computed(() => phase.value === 'progress' || phase.value === 'restarting');

const server = useServerStore();
watch(working, (following) => {
  server.awaited = following;
});
onBeforeUnmount(() => {
  server.awaited = false;
});

const progress = computed(() =>
  phase.value === 'restarting' ? null : (task.value?.progress ?? null),
);

const step = computed(() => {
  if (phase.value === 'restarting') {
    return t('updateStep_restarting');
  }
  const detail = task.value?.detail || 'downloading';
  const downloading = detail.match(/^downloading-(\w+)$/);
  if (downloading) {
    return t('updateStep_downloadingComponent', {
      component: t(`nasComponent_${downloading[1]}`),
    });
  }

  return t(`updateStep_${detail}`);
});

const shown = computed({
  get: () => open.value,
  set: (value: boolean) => {
    if (!working.value) {
      open.value = value;
    }
  },
});

async function start() {
  failure.value = '';
  try {
    const { task: id } = await request<{ task: string }>('/launcher/updates', {
      method: 'POST',
      body: '{}',
    });
    task.value = { id, detail: 'downloading', progress: null } as UserTask;
    phase.value = 'progress';
  } catch (error) {
    fail(failureMessage(error));
  }
}

function fail(message: string) {
  failure.value = message;
  phase.value = 'failed';
}

async function followTask() {
  try {
    const found = (await request<UserTask[]>('/tasks')).find((item) => item.id === task.value?.id);
    if (found?.state === 'failed') {
      fail(localizedReason(found.detail) || t('requestFailed'));
    } else if (found && found.state !== 'done') {
      task.value = found;
    } else if (engineOnly.value) {
      phase.value = 'done';
    } else {
      handedOver = true;
      phase.value = 'restarting';
    }
  } catch {
    wentDown = true;
    phase.value = 'restarting';
  }
}

async function leave() {
  await useShellStore().endSession();
  await logout().catch(() => globalThis.location.assign('/login'));
}

/**
 * The new launcher answers before the NAS restarts, so the versions count only once no update is
 * under way.
 */
async function followRestart() {
  try {
    const running = await request<NasUpdates>('/launcher/updates');
    if (running.updating) {
      handedOver = true;
      wentDown = true;
      return;
    }
    const updated = props.components.every(
      (planned) =>
        running.components.find((item) => item.component === planned.component)?.currentVersion ===
        planned.availableVersion,
    );
    if (updated) {
      await leave();
    } else if (!handedOver) {
      phase.value = 'progress';
    } else if (wentDown || ++idle >= IDLE_LIMIT) {
      fail(t('launcherRolledBack'));
    }
  } catch {
    wentDown = true;
  }
}

/** One question at a time, since a NAS that is restarting leaves them without an answer. */
async function follow() {
  if (asking || !working.value) {
    return;
  }
  asking = true;
  await (phase.value === 'progress' ? followTask() : followRestart());
  asking = false;
}

usePolling(
  follow,
  computed(() => POLL_MS),
);

</script>

<template>
  <CommonModal
    v-model="shown"
    :title="t('launcherUpdateTitle')"
    :hide-close-button="working"
    data-testid="launcher_update_modal"
  >
    <div v-if="phase === 'confirm'" class="app_stack">
      <NasComponentVersions
        :components="components"
        testid="launcher_update_plan"
        row-testid="launcher_update_component"
      />
      <p class="muted">{{ engineOnly ? t('cipherUpdateConfirm') : t('launcherUpdateConfirm') }}</p>
    </div>

    <div v-else-if="working" class="app_stack" aria-live="polite">
      <NasComponentVersions
        :components="components"
        testid="launcher_update_working"
        row-testid="launcher_update_working"
      />
      <ProgressBar :value="progress" :label="t('launcherUpdateTitle')" />
      <p class="muted" data-testid="launcher_update_step">{{ step }}</p>
    </div>

    <AlertBanner v-else-if="phase === 'done'" tone="success" data-testid="launcher_update_done">
      {{ t('cipherUpdated') }}
    </AlertBanner>

    <AlertBanner v-else tone="error" data-testid="launcher_update_failed">
      {{ failure }}
    </AlertBanner>

    <template #footer>
      <template v-if="phase === 'confirm'">
        <button type="button" @click="open = false">{{ t('cancel') }}</button>
        <button type="button" class="primary" data-testid="launcher_update_start" @click="start">
          {{ t('startUpdate') }}
        </button>
      </template>
      <button
        v-else-if="phase === 'failed' || phase === 'done'"
        type="button"
        @click="open = false"
      >
        {{ t('close') }}
      </button>
    </template>
  </CommonModal>
</template>
