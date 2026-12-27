import { mount, flushPromises } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import GeneralSettingsTab from '@/apps/nas-system-settings/components/tabs/GeneralSettingsTab.vue';
import { useSettingsStore } from '@/apps/nas-system-settings/store';
import { request } from '@/api/client';
import { setLocale } from '@/i18n';
import type { GeneralSettings } from '@/apps/nas-system-settings/types/general';

vi.mock('@/api/client', () => ({ request: vi.fn() }));

const settings: GeneralSettings = {
  nasName: 'nas',
  theme: 'system',
  themes: { light: 'default', dark: 'default' },
  language: 'it',
  createShortcut: false,
  desktopIconSize: 'large',
  clock: 'off',
  clockDate: false,
  clockPosition: 'top',
  clockFormat: 'h24',
  glass: false,
  glassLevel: 50,
  accent: '',
  background: {
    mode: 'gradient',
    image: '/wallpapers/landscape.svg',
    blur: 0,
    intensity: 35,
    color: '#258ac0',
    direction: 135,
    pattern: 'multiple',
    size: 60,
  },
};

beforeEach(() => {
  setActivePinia(createPinia());
  setLocale('it');
  vi.mocked(request).mockReset();
});

const puts = () =>
  vi.mocked(request).mock.calls.filter(([, options]) => options?.method === 'PUT').length;

describe('general preferences', () => {
  it('saves a moment after the last change, once for changes in a row, and switches locale', async () => {
    vi.useFakeTimers();
    vi.mocked(request)
      .mockResolvedValueOnce(settings)
      .mockImplementation(async (_path, options) => JSON.parse(String(options?.body)));
    const store = useSettingsStore();
    await store.load();
    const wrapper = mount(GeneralSettingsTab);
    expect(wrapper.find('[data-testid="settings_save"]').exists()).toBe(false);
    await wrapper.get('[data-testid="settings_nas_name"]').setValue('home-nas');
    await wrapper.get('[data-testid="settings_theme"]').setValue('light');
    await wrapper.get('[data-testid="settings_language"]').setValue('en');
    const sizes = wrapper.get('[data-testid="settings_desktop_icon_size"]');
    expect(sizes.findAll('label').map((item) => item.text())).toEqual([
      'Piccole',
      'Medie',
      'Grandi',
      'Molto grandi',
    ]);
    await wrapper.get('[data-testid="settings_desktop_icon_size_xlarge"]').setValue(true);
    await wrapper.get('[data-testid="settings_background_direction_90"]').setValue(true);
    expect(puts()).toBe(0);

    await vi.advanceTimersByTimeAsync(700);
    await flushPromises();
    expect(puts()).toBe(1);
    expect(store.general?.theme).toBe('light');
    expect(store.general?.nasName).toBe('home-nas');
    expect(wrapper.get('[data-testid="settings_nas_address"]').text()).toContain('home-nas.local');
    expect(store.general?.desktopIconSize).toBe('xlarge');
    expect(store.general?.background.direction).toBe(90);

    await wrapper.get('[data-testid="settings_nas_name"]').setValue('-bad');
    await vi.advanceTimersByTimeAsync(700);
    await flushPromises();
    expect(puts()).toBe(1);
    expect(wrapper.get('[data-testid="settings_nas_address"]').text()).toContain('home-nas.local');
    wrapper.unmount();
    vi.useRealTimers();
    setLocale('it');
  });

  it('shows the clock in one place at a time, with the date in both and the position only on the desktop', async () => {
    const store = useSettingsStore();
    store.general = structuredClone(settings);
    vi.mocked(request).mockImplementation(async (_path, options) =>
      JSON.parse(String(options?.body)),
    );
    const wrapper = mount(GeneralSettingsTab);
    const input = (name: string) =>
      wrapper.get<HTMLInputElement>(`[data-testid="settings_clock_${name}_input"]`);
    const checked = () => ['desktop', 'date', 'header'].map((name) => input(name).element.checked);

    expect(checked()).toEqual([false, false, false]);
    const group = (name: string) =>
      wrapper.get<HTMLButtonElement>(`[data-testid="settings_clock_${name}"]`).element
        .parentElement as HTMLFieldSetElement;
    const disabled = () => [
      input('date').element.disabled,
      group('position_top').disabled,
      group('format_h24').disabled,
    ];
    expect(disabled()).toEqual([true, true, true]);

    await input('desktop').setValue(true);
    expect(disabled()).toEqual([false, false, false]);
    await wrapper.get('[data-testid="settings_clock_position_bottomRight"]').trigger('click');
    await wrapper.get('[data-testid="settings_clock_format_h12"]').trigger('click');
    await input('date').setValue(true);
    expect(checked()).toEqual([true, true, false]);

    await input('header').setValue(true);
    expect(checked()).toEqual([false, true, true]);
    expect(disabled()).toEqual([false, true, false]);

    await wrapper.get('form').trigger('submit');
    await flushPromises();
    expect(store.general).toMatchObject({
      clock: 'header',
      clockDate: true,
      clockPosition: 'bottomRight',
      clockFormat: 'h12',
    });

    await input('header').setValue(false);
    await wrapper.get('form').trigger('submit');
    await flushPromises();
    expect(store.general?.clock).toBe('off');
    wrapper.unmount();
  });

  it('saves the glass effect, with a level only while it is on', async () => {
    const store = useSettingsStore();
    store.general = structuredClone(settings);
    vi.mocked(request).mockImplementation(async (_path, options) =>
      JSON.parse(String(options?.body)),
    );
    const wrapper = mount(GeneralSettingsTab);
    const level = wrapper.get<HTMLInputElement>('[data-testid="settings_glass_level"]');
    expect(level.element.disabled).toBe(true);

    await wrapper.get('[data-testid="settings_glass_input"]').setValue(true);
    expect(level.element.disabled).toBe(false);
    await level.setValue(80);
    await wrapper.get('form').trigger('submit');
    await flushPromises();
    expect(store.general).toMatchObject({ glass: true, glassLevel: 80 });
    wrapper.unmount();
  });

  it('offers the themes of the type chosen and keeps one for each type', async () => {
    vi.mocked(request)
      .mockResolvedValueOnce(settings)
      .mockImplementation(async (_path, options) => JSON.parse(String(options?.body)));
    const store = useSettingsStore();
    await store.load();
    const wrapper = mount(GeneralSettingsTab);
    const options = () =>
      wrapper
        .get('[data-testid="settings_theme_name"]')
        .findAll('option')
        .map((item) => item.text());

    expect(options()).toEqual(['Predefinito', 'Sabbia', 'Lavanda', 'Ghiaccio']);
    await wrapper.get('[data-testid="settings_theme_name"]').setValue('sand');
    await wrapper.get('[data-testid="settings_theme"]').setValue('dark');
    expect(options()).toEqual(['Predefinito', 'Grafite', 'Notte', 'Bosco']);
    expect(
      (wrapper.get('[data-testid="settings_theme_name"]').element as HTMLSelectElement).value,
    ).toBe('default');
    await wrapper.get('[data-testid="settings_theme_name"]').setValue('forest');

    await wrapper.get('form').trigger('submit');
    await flushPromises();

    expect(store.general?.themes).toEqual({ light: 'sand', dark: 'forest' });
    wrapper.unmount();
  });
});
