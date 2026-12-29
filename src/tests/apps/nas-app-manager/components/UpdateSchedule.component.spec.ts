import { mount } from '@vue/test-utils';
import { reactive } from 'vue';
import { beforeEach, expect, it } from 'vitest';
import UpdateSchedule from '@/apps/nas-app-manager/components/UpdateSchedule.vue';
import { setLocale } from '@/i18n';
import type { ManagerSettings } from '@/apps/nas-app-manager/types';

beforeEach(() => setLocale('it'));

function schedule(settings: ManagerSettings) {
  return mount(UpdateSchedule, {
    props: {
      modelValue: reactive(settings),
      'onUpdate:modelValue': () => undefined,
    },
  });
}

it('installs on opening only while it also checks on opening', async () => {
  const settings: ManagerSettings = {
    checkOnOpen: false,
    updateOnOpen: false,
  };
  const wrapper = schedule(settings);
  const update = wrapper.get('[data-testid="app_manager_update_on_open_input"]');

  expect(update.attributes('disabled')).toBeDefined();

  await wrapper.get('[data-testid="app_manager_check_on_open_input"]').setValue(true);
  expect(update.attributes('disabled')).toBeUndefined();
  await update.setValue(true);
  expect(settings).toMatchObject({ checkOnOpen: true, updateOnOpen: true });

  await wrapper.get('[data-testid="app_manager_check_on_open_input"]').setValue(false);
  expect(settings).toMatchObject({ checkOnOpen: false, updateOnOpen: false });
  expect(update.attributes('disabled')).toBeDefined();
});
