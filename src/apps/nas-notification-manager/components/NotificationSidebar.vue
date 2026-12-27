<script setup lang="ts">

import { t } from '@/i18n';
import { useNotificationsStore } from '../store';
import { LEVELS } from '../levels';
import { sourceLabel } from '../text';
import CommonIcon from '@/components/commons/CommonIcon.vue';
import bellIcon from '@/assets/icons/system/bell.svg';

const notifications = useNotificationsStore();

const filters = [{ value: '', label: 'all', icon: bellIcon }, ...LEVELS];

</script>

<template>
  <aside class="notifications_sidebar" :aria-label="t('filters')">
    <nav class="notifications_levels" :aria-label="t('level')">
      <button
        v-for="level in filters"
        :key="level.label"
        type="button"
        :aria-pressed="notifications.tone === level.value"
        :disabled="!notifications.hasNotifications"
        :data-testid="`notifications_tone_${level.label}`"
        @click="notifications.tone = level.value"
      >
        <CommonIcon :src="level.icon" size="small" />
        {{ t(level.label) }}
      </button>
    </nav>

    <label class="notifications_origin">
      <span class="muted">{{ t('source') }}</span>
      <select
        v-model="notifications.source"
        name="notification_source"
        :disabled="!notifications.hasNotifications"
        data-testid="notifications_source"
      >
        <option value="">{{ t('allSources') }}</option>
        <option v-for="value in notifications.sourceOptions" :key="value" :value="value">
          {{ sourceLabel(value) }}
        </option>
      </select>
    </label>
  </aside>
</template>

<style scoped lang="scss">

.notifications_sidebar {
  @extend %stack;
  gap: $space_6;
  width: $settings_sidebar_width;
  flex-shrink: 0;

  @media (max-width: $breakpoint_medium) {
    width: 100%;
  }
}

.notifications_levels {
  @extend %stack;
  gap: $space_2;

  @media (max-width: $breakpoint_medium) {
    flex-direction: row;
    overflow-x: auto;
  }

  button {
    justify-content: start;
    text-align: left;

    @media (max-width: $breakpoint_medium) {
      flex-shrink: 0;
    }
  }
}

.notifications_origin {
  flex-direction: column;
  align-items: stretch;
  gap: $space_2;

  select {
    width: 100%;
  }
}

</style>
