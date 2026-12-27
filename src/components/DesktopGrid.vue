<script setup lang="ts">

import { computed, useTemplateRef } from 'vue';
import { useAppsStore } from '@/stores/appsStore';
import { useShellStore } from '@/stores/shellStore';
import { useSettingsStore } from '@/apps/nas-system-settings/store';
import { useDragOrder } from '@/composables/useDragOrder';
import { t } from '@/i18n';
import type { DesktopItem } from '@/types/types';

import CommonSpinner from '@/components/commons/CommonSpinner.vue';
import DesktopClock from '@/components/desktop/DesktopClock.vue';
import GridItem from '@/components/desktop/GridItem.vue';
import ShortcutContextMenu from '@/components/desktop/ShortcutContextMenu.vue';

const apps = useAppsStore();
const shell = useShellStore();
const settings = useSettingsStore();
const iconSize = computed(() => settings.general?.desktopIconSize ?? 'large');
const shortcutMenu = useTemplateRef<InstanceType<typeof ShortcutContextMenu>>('shortcutMenu');

const { dragged, target, press, step, endsDrag } = useDragOrder(
  () => apps.desktopItems.map((item) => item.key),
  (order) =>
    void apps.reorder(
      order.map((key) => {
        const item = apps.desktopItems.find((entry) => entry.key === key)!;
        return { kind: item.kind, target: item.target };
      }),
    ),
);

function open(item: DesktopItem) {
  if (endsDrag()) {
    return;
  }
  if (item.kind === 'folder') {
    if (!item.available) {
      apps.errorMessage = t('explorerUnavailable');
      return;
    }
    shell.open('nas-file-manager', { location: `?${new URLSearchParams({ path: item.target })}` });
  } else {
    shell.open(item.target);
  }
}

</script>

<template>
  <div class="desktop_surface">
    <DesktopClock
      v-if="settings.general?.clock === 'desktop'"
      :show-date="settings.general.clockDate"
      :position="settings.general.clockPosition"
    />

    <p v-if="apps.errorMessage" role="alert">{{ apps.errorMessage }}</p>
    <CommonSpinner
      v-if="apps.loading && !apps.desktopItems.length"
      size="large"
      centered
      testid="desktop_loading"
    />

    <ul
      v-else
      class="desktop_grid"
      :class="`desktop_grid_${iconSize}`"
      :data-icon-size="iconSize"
      :aria-label="t('desktop')"
    >
      <GridItem
        v-for="item in apps.desktopItems"
        :key="item.key"
        :data-testid="`desktop_shortcut_${item.kind === 'app' ? item.target : item.key}`"
        :data-drag-id="item.key"
        :class="{
          desktop_dragged: dragged === item.key,
          desktop_drop_target: dragged && target === item.key && dragged !== item.key,
        }"
        :name="item.name"
        :icon="item.icon"
        @pointerdown="press(item.key, $event)"
        @open="open(item)"
        @context="shortcutMenu?.show(item.key, $event)"
        @move="step(item.key, $event)"
      />
    </ul>

    <ShortcutContextMenu ref="shortcutMenu" testid="desktop_shortcut_menu" />
  </div>
</template>

<style scoped lang="scss">

.desktop_surface {
  @extend %full_wh;
  display: flex;
  flex-direction: column;
  overflow: auto;
  padding: $space_5;
}

.desktop_grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(var(--desktop-cell), 1fr));
  flex-shrink: 0;
  gap: $space_3;
  margin-bottom: $space_5;
  align-items: start;
}

@each $name, $icon, $cell in $desktop_icon_sizes {
  .desktop_grid_#{$name} {
    --desktop-icon: #{$icon};
    --desktop-cell: #{$cell};
  }
}

.desktop_dragged {
  opacity: $opacity_dragged;
}

.desktop_drop_target {
  @include focus-ring;
  border-radius: $radius_control;
}

</style>
