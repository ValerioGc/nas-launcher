import { mount } from '@vue/test-utils';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { nextTick } from 'vue';
import DesktopClock from '@/components/desktop/DesktopClock.vue';
import HeaderClock from '@/components/header/HeaderClock.vue';
import { setLocale } from '@/i18n';

beforeEach(() => {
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
    expect(texts()).toEqual([expect.stringMatching(/^12:00\sAM$/), 'Tuesday, January 6']);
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

  it('shortens the date in the top bar', () => {
    const wrapper = mount(HeaderClock);
    expect(wrapper.findAll('span').map((item) => item.text())).toEqual(['23:58', 'lun 5 gen']);
    wrapper.unmount();
  });
});
