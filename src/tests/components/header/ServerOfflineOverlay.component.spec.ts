import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { nextTick } from 'vue';
import { expect, it, vi } from 'vitest';
import ServerOfflineOverlay from '@/components/header/ServerOfflineOverlay.vue';
import { useServerStore } from '@/stores/serverStore';
import { setLocale } from '@/i18n';

vi.mock('@/api/client', () => ({ request: vi.fn() }));

it('covers the console while the NAS does not answer, and cannot be closed', async () => {
  setLocale('it');
  setActivePinia(createPinia());
  const wrapper = mount(ServerOfflineOverlay, { attachTo: document.body });
  const shown = () => document.querySelector('[data-testid="server_offline"]');
  expect(shown()).toBeNull();

  useServerStore().offline = true;
  await nextTick();
  expect(shown()?.textContent).toContain('Il NAS è spento o non raggiungibile dalla rete.');
  document.querySelector<HTMLElement>('[data-testid="common_modal_backdrop"]')?.click();
  await nextTick();
  expect(shown()).not.toBeNull();
  wrapper.unmount();
});
