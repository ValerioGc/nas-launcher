import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import NoticeRecover from '@/apps/nas-notification-manager/components/NoticeRecover.vue';
import { request } from '@/api/client';
import { setLocale } from '@/i18n';
import type { AppNotification } from '@/apps/nas-notification-manager/types';

vi.mock('@/api/client', () => ({ request: vi.fn() }));

const stopped: AppNotification = {
  id: '7',
  key: 'processNotResponding',
  params: { process: 'nas-file-manager', name: 'Files' },
  title: 'Process not responding',
  message: 'Files does not answer, although its service is running.',
  tone: 'warning',
  at: 0,
  read: false,
  source: 'nas-app-manager',
};

beforeEach(() => {
  setLocale('en');
  vi.mocked(request).mockReset();
});

describe('NoticeRecover', () => {
  it('shows nothing for a notification that names no stopped process', () => {
    const wrapper = mount(NoticeRecover, { props: { item: { ...stopped, key: 'appRemoved' } } });
    expect(wrapper.find('button').exists()).toBe(false);
  });

  it('restarts the process and says what happened', async () => {
    let finish: (value: unknown) => void = () => undefined;
    vi.mocked(request).mockReturnValueOnce(
      new Promise((resolve) => {
        finish = resolve;
      }),
    );
    const wrapper = mount(NoticeRecover, { props: { item: stopped } });
    const button = wrapper.get('[data-testid="notice_recover_7"]');
    expect(button.text()).toBe('Restart');

    await button.trigger('click');
    expect(button.attributes('disabled')).toBeDefined();
    finish({ restarted: true });
    await flushPromises();

    expect(request).toHaveBeenCalledWith(
      '/processes/nas-file-manager/recover',
      expect.objectContaining({ method: 'POST', signal: expect.any(AbortSignal) }),
    );
    expect(wrapper.get('[role="status"]').text()).toBe('Process restarted.');
    expect(button.attributes('disabled')).toBeUndefined();
  });

  it('leaves alone a process that answers again, and reports a refusal', async () => {
    vi.mocked(request).mockResolvedValueOnce({ restarted: false });
    const wrapper = mount(NoticeRecover, { props: { item: stopped } });
    await wrapper.get('button').trigger('click');
    await flushPromises();
    expect(wrapper.get('[role="status"]').text()).toBe(
      'The process answers again, no restart needed.',
    );

    vi.mocked(request).mockRejectedValueOnce(new Error('unknown application'));
    await wrapper.get('button').trigger('click');
    await flushPromises();
    expect(wrapper.get('[role="status"]').text()).toBe('Restart failed (unknown application).');
  });
});
