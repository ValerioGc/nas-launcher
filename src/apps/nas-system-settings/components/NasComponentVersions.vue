<script setup lang="ts">

import { t } from '@/i18n';
import type { ComponentUpdate } from '../types/update';

import CommonIcon from '@/components/commons/CommonIcon.vue';
import chevronIcon from '@/assets/icons/navigation/chevron_right.svg';

interface Props {
  components: ComponentUpdate[];
  testid: string;
  rowTestid?: string;
}

withDefaults(defineProps<Props>(), { rowTestid: 'nas_component' });

</script>

<template>
  <ul class="component_list" :data-testid="testid">
    <li
      v-for="item in components"
      :key="item.component"
      :class="{ component_outdated: item.availableVersion }"
      :data-testid="`${rowTestid}_${item.component}`"
    >
      <span class="component_name">{{ t(`nasComponent_${item.component}`) }}</span>
      <span class="component_versions">
        <span
          class="installed_version"
          :class="{ muted: !item.currentVersion || item.availableVersion }"
          :title="t('installedVersion')"
          >{{ item.currentVersion ?? '-' }}</span
        >
        <template v-if="item.availableVersion">
          <CommonIcon :src="chevronIcon" size="small" tinted />
          <span class="update_version" :title="t('availableVersion')">{{
            item.availableVersion
          }}</span>
        </template>
      </span>
    </li>
  </ul>
</template>

<style scoped lang="scss">

.component_list {
  display: grid;
  margin: 0;
  padding: 0;
  list-style: none;
  gap: $space_2;

  li {
    @extend %panel_sunken;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: $space_2 $space_4;
    padding: $space_3 $space_4;
    border-radius: $radius_control;
  }

  .component_outdated {
    border-left: $border_thin * 3 solid var(--status-success);
  }
}

.component_name {
  font-weight: 600;
}

.component_versions {
  display: inline-flex;
  align-items: center;
  gap: $space_2;
  font-variant-numeric: tabular-nums;
}

.update_version {
  @extend %badge;
  border-color: var(--status-success);
  color: var(--status-success);
  font-weight: 600;
}

</style>
