import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import AutomaticCheck from '@/apps/nas-system-settings/components/AutomaticCheck.vue';
import { request } from '@/api/client';
import { setLocale } from '@/i18n';

vi.mock('@/api/client', () => ({ request: vi.fn() }));

const PATH = '/settings/update-check';
let saved = { onStart: false, periodic: false, frequency: 'daily' };

beforeEach(() => {
  setLocale('it');
  saved = { onStart: false, periodic: false, frequency: 'daily' };
  vi.mocked(request)
    .mockReset()
    .mockImplementation(async (_path, init) => {
      if (init?.method === 'PUT') {
        saved = JSON.parse(String(init.body));
      }
      return saved as never;
    });
});

async function mounted() {
  const wrapper = mount(AutomaticCheck);
  await flushPromises();
  return wrapper;
}

describe('the automatic check of the updates', () => {
  it('saves the check at the start of the NAS as soon as it is chosen', async () => {
    const wrapper = await mounted();
    await wrapper.get('[data-testid="updates_on_start_input"]').setValue(true);
    await flushPromises();

    expect(request).toHaveBeenCalledWith(PATH, {
      method: 'PUT',
      body: '{"onStart":true,"periodic":false,"frequency":"daily"}',
    });
    const box = wrapper.get('[data-testid="updates_on_start_input"]').element;
    expect((box as HTMLInputElement).checked).toBe(true);
  });

  it('offers the frequency only while the periodic check is on', async () => {
    const wrapper = await mounted();
    const frequency = () => wrapper.get('[data-testid="updates_frequency"]');
    expect(frequency().attributes('disabled')).toBeDefined();

    await wrapper.get('[data-testid="updates_auto_check_input"]').setValue(true);
    await flushPromises();
    expect(frequency().attributes('disabled')).toBeUndefined();
    await frequency().setValue('weekly');
    await flushPromises();

    expect(saved).toEqual({ onStart: false, periodic: true, frequency: 'weekly' });
  });

  it('goes back to the saved choice when the NAS refuses a new one', async () => {
    const wrapper = await mounted();
    vi.mocked(request).mockRejectedValueOnce(new Error('refused'));
    const box = wrapper.get('[data-testid="updates_on_start_input"]');
    await box.setValue(true);
    await flushPromises();

    expect(wrapper.find('[data-testid="settings_error"]').exists()).toBe(true);
    expect((box.element as HTMLInputElement).checked).toBe(false);
  });
});
