<script setup lang="ts">

import { onMounted, watch } from 'vue';
import { t } from '@/i18n';
import { useShellStore } from '@/stores/shellStore';
import { isLevel } from './levels';
import { useNotificationsStore } from './store';

import AppView from '@/apps/AppView.vue';
import CommonSpinner from '@/components/commons/CommonSpinner.vue';
import NotificationToolbar from './components/NotificationToolbar.vue';
import NotificationSidebar from './components/NotificationSidebar.vue';
import NotificationList from './components/NotificationList.vue';
import CommonEmpty from '@/components/commons/CommonEmpty.vue';
import notificationIcon from '@/assets/icons/system/bell.svg';

const notifications = useNotificationsStore();

const shell = useShellStore();

function showLevel(query: string) {
  if (isLevel(query)) {
    notifications.reset();
    notifications.setTone(query);
  }
}

watch(() => shell.launchQuery, showLevel);

onMounted(() => {
  notifications.reset();
  showLevel(shell.launchQuery);
  notifications.load();
  notifications.loadSources();
});

</script>

<template>
  <AppView :name="t('notifications')">
    <div class="notifications_app">
      <NotificationSidebar />

      <div class="app_stack notifications_main">
        <NotificationToolbar />

        <p v-if="notifications.managerError" class="app_error" role="alert">
          {{ notifications.managerError }}
        </p>
        <CommonSpinner v-if="notifications.loading" />
        <output
          v-else-if="notifications.filtered && notifications.visible.length"
          data-testid="notifications_matches"
        >
          {{ t('matchingNotifications', { count: notifications.visible.length }) }}
        </output>

        <NotificationList v-if="notifications.visible.length" />
        <CommonEmpty
          v-else-if="!notifications.loading"
          class="notifications_empty"
          :icon="notificationIcon"
          :title="t(notifications.filtered ? 'noMatches' : 'noNotifications')"
          testid="notifications_empty"
        />
      </div>
    </div>
  </AppView>
</template>

<style scoped lang="scss">

.notifications_app {
  display: flex;
  gap: $space_5;
  height: 100%;
  min-height: 0;

  @media (max-width: $breakpoint_medium) {
    flex-direction: column;
  }
}

.notifications_main {
  flex: 1;
  min-width: 0;
  min-height: 0;
}

.notifications_empty {
  flex: 1;
  min-height: 0;
}

</style>
