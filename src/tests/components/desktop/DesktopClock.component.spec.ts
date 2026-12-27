import { mount } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import DesktopClock from '@/components/desktop/DesktopClock.vue';
import HeaderClock from '@/components/header/HeaderClock.vue';
import { setLocale } from '@/i18n';
import { useSettingsStore } from '@/apps/nas-system-settings/store';
import type { GeneralSettings } from '@/apps/nas-system-settings/types/general';

beforeEach(() => {
  setActivePinia(createPinia());
  vi.useFakeTimers();
  vi.setSystemTime(new Date(2026, 0, 5, 23, 58, 58));
  setLocale('it');
});

afterEach(() => {
  vi.useRealTimers();
  setLocale('it');
});

describe('clock', () => {
  it('follows the minute, the day and the language', async () => {
    const wrapper = mount(DesktopClock, { props: { showDate: true } });
    const texts = () => wrapper.findAll('p').map((item) => item.text());
    expect(texts()).toEqual(['23:58', 'lunedì 5 gennaio']);

    await vi.advanceTimersByTimeAsync(3000);
    expect(texts()).toEqual(['23:59', 'lunedì 5 gennaio']);

    await vi.advanceTimersByTimeAsync(60_000);
    expect(texts()).toEqual(['00:00', 'martedì 6 gennaio']);

    setLocale('en');
    await nextTick();
    expect(texts()).toEqual(['00:00', 'Tuesday, January 6']);
    wrapper.unmount();
  });

  it.each([
    ['it', 'h24', 9, '09:05'],
    ['it', 'h12', 9, '9:05 AM'],
    ['it', 'h12', 0, '12:05 AM'],
    ['en', 'h24', 0, '00:05'],
    ['en', 'h12', 13, '1:05 PM'],
  ] as const)('writes the time in %s on %s at %i', (language, clockFormat, hour, expected) => {
    vi.setSystemTime(new Date(2026, 0, 5, hour, 5));
    setLocale(language);
    useSettingsStore().general = { clockFormat } as GeneralSettings;
    const wrapper = mount(DesktopClock);
    expect(wrapper.text().replace(/\s/g, ' ')).toBe(expected);
    wrapper.unmount();
  });

  it('is right as soon as a page left in the background comes back', async () => {
    const visibility = vi.spyOn(document, 'visibilityState', 'get').mockReturnValue('hidden');
    const wrapper = mount(DesktopClock);
    await vi.advanceTimersByTimeAsync(10 * 60_000);
    expect(wrapper.text()).toBe('23:58');

    visibility.mockReturnValue('visible');
    document.dispatchEvent(new Event('visibilitychange'));
    await nextTick();
    expect(wrapper.text()).toBe('00:08');
    visibility.mockRestore();
    wrapper.unmount();
  });

  it('writes the time alone in the top bar, or with the short date', async () => {
    const wrapper = mount(HeaderClock);
    expect(wrapper.text()).toBe('23:58');

    await wrapper.setProps({ showDate: true });
    expect(wrapper.findAll('span').map((item) => item.text())).toEqual(['23:58', 'lun 5 gen']);
    wrapper.unmount();
  });
});
