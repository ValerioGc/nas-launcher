import { createPinia, setActivePinia } from 'pinia';
import { flushPromises, mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import SystemReset from '@/apps/nas-system-settings/components/SystemReset.vue';
import { request } from '@/api/client';
import { setLocale } from '@/i18n';
import type { ResetAction, ResetState } from '@/apps/nas-system-settings/types/reset';

vi.mock('@/api/client', () => ({ request: vi.fn() }));

beforeEach(() => {
  setActivePinia(createPinia());
  setLocale('it');
  vi.mocked(request).mockReset();
});

afterEach(() => {
  document.body.innerHTML = '';
});

async function mountWith(state: ResetState, action: ResetAction = 'factoryReset') {
  vi.mocked(request).mockResolvedValue(state);
  const wrapper = mount(SystemReset, { attachTo: document.body, props: { action } });
  await flushPromises();
  return wrapper;
}

describe('SystemReset', () => {
  it('says the data disks are not touched, and asks for a confirmation first', async () => {
    const wrapper = await mountWith({
      available: true,
      reason: null,
      running: false,
      failed: false,
    });

    expect(wrapper.text()).toContain('I dischi dati e i relativi file restano invariati');
    expect(wrapper.find('[data-testid="factory_reset_unavailable"]').exists()).toBe(false);
    expect(
      wrapper.get('[data-testid="factory_reset_button"] [data-testid="common_icon"]').classes(),
    ).toContain('common_icon_tinted');
    await wrapper.get('[data-testid="factory_reset_button"]').trigger('click');
    await flushPromises();

    expect(document.querySelector('[data-testid="factory_reset_form"]')).not.toBeNull();
    expect(vi.mocked(request).mock.calls).toEqual([['/system/reset']]);
    wrapper.unmount();
  });

  it.each([
    ['disabled', 'non disponibile in questa installazione'],
    ['noWizard', 'la configurazione guidata non è installata'],
    ['noOriginalState', 'manca la copia della configurazione originale'],
  ] as const)('explains why it cannot reset: %s', async (reason, text) => {
    const wrapper = await mountWith({ available: false, reason, running: false, failed: false });

    expect(wrapper.get('[data-testid="factory_reset_unavailable"]').text()).toContain(text);
    expect(
      wrapper.get('[data-testid="factory_reset_button"]').attributes('disabled'),
    ).toBeDefined();
    wrapper.unmount();
  });

  it('offers the removal with its own state and confirmation', async () => {
    const wrapper = await mountWith(
      { available: true, reason: null, running: false, failed: false },
      'removal',
    );
    expect(wrapper.get('h2').text()).toBe('Disinstallazione');
    await wrapper.get('[data-testid="removal_button"]').trigger('click');
    await flushPromises();
    expect(document.querySelector('[data-testid="removal_form"]')).not.toBeNull();
    expect(vi.mocked(request).mock.calls).toEqual([['/system/removal']]);
    wrapper.unmount();
  });

  it.each([
    ['disabled', 'non disponibile in questa installazione'],
    ['noWizard', 'non è installata o non è aggiornata'],
    ['noOriginalState', 'manca la copia della configurazione originale'],
  ] as const)('explains why it cannot remove the NAS: %s', async (reason, text) => {
    const wrapper = await mountWith(
      { available: false, reason, running: false, failed: false },
      'removal',
    );
    expect(wrapper.get('[data-testid="removal_unavailable"]').text()).toContain(text);
    expect(wrapper.get('[data-testid="removal_button"]').attributes('disabled')).toBeDefined();
    wrapper.unmount();
  });
});
