<script setup lang="ts">

import { computed } from 'vue';
import { t } from '@/i18n';
import { useAppsStore } from '@/stores/appsStore';

import CommonSwitch from '@/components/commons/CommonSwitch.vue';

interface Props {
  /** The applications that can be chosen. */
  exportable: readonly string[];
  /** Lists those only, installed or not, as for the applications inside a file. */
  only?: boolean;
  disabled?: boolean;
}

const props = withDefaults(defineProps<Props>(), { only: false, disabled: false });

const selected = defineModel<string[]>({ required: true });

const apps = useAppsStore();

const listed = computed(() =>
  props.only
    ? props.exportable.map((id) => ({
        id,
        name: apps.apps.find((app) => app.id === id)?.name ?? id,
      }))
    : apps.apps,
);
const rows = computed(() =>
  listed.value
    .map(({ id, name }) => ({ id, name, exportable: props.exportable.includes(id) }))
    .sort(
      (left, right) =>
        Number(right.exportable) - Number(left.exportable) || left.name.localeCompare(right.name),
    ),
);

function toggle(id: string, chosen: boolean) {
  selected.value = chosen
    ? [...selected.value, id]
    : selected.value.filter((current) => current !== id);
}

</script>

<template>
  <fieldset class="config_app_picker" :disabled="disabled" data-testid="config_apps">
    <legend>{{ t('configApps') }}</legend>
    <p v-if="!only" class="muted">{{ t('configAppsNote') }}</p>
    <ul class="config_app_list">
      <li v-for="app in rows" :key="app.id">
        <CommonSwitch
          :model-value="selected.includes(app.id)"
          :label="app.name"
          :disabled="disabled || !app.exportable"
          :testid="`config_app_${app.id}`"
          @update:model-value="toggle(app.id, $event)"
        />
        <small v-if="!app.exportable" class="muted">{{ t('configAppNoSettings') }}</small>
      </li>
    </ul>
  </fieldset>
</template>

<style scoped lang="scss">

.config_app_picker {
  display: grid;
  gap: $space_2;
  min-width: 0;
  margin: 0;
  padding: 0;
  border: 0;

  legend {
    padding: 0;
    font-weight: 600;
  }

  p {
    margin: 0;
  }
}

.config_app_list {
  @extend %panel;
  max-height: $space_10 * 4;
  margin: 0;
  padding: $space_2;
  overflow-y: auto;
  list-style: none;

  li {
    display: flex;
    align-items: center;
    gap: $space_2;
    padding: $space_2;
  }

  small {
    margin-left: auto;
  }
}

</style>
