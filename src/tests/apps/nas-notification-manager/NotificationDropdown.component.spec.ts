import { mount, flushPromises } from '@vue/test-utils';
import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, expect, it, vi } from 'vitest';
import NotificationDropdown from '@/apps/nas-notification-manager/components/NotificationDropdown.vue';
import { useNotificationsStore } from '@/apps/nas-notification-manager/store';
import { useShellStore } from '@/stores/shellStore';
import { request } from '@/api/client';
import { setLocale } from '@/i18n';

vi.mock('@/api/client', () => ({ request: vi.fn() }));

beforeEach(() => {
  setActivePinia(createPinia());
  setLocale('it');
  vi.mocked(request).mockReset();
  useNotificationsStore().items = [
    {
      id: '1',
      title: 'Backup',
      message: 'Done',
      tone: 'success',
      at: 0,
      read: false,
      source: 'system',
    },
  ];
});

it('deletes through its icon without opening the app or marking the notification read', async () => {
  let finish!: () => void;
  vi.mocked(request).mockReturnValue(
    new Promise<void>((resolve) => {
      finish = resolve;
    }),
  );

  const shell = useShellStore();
  const open = vi.spyOn(shell, 'open');
  const wrapper = mount(NotificationDropdown);
  await wrapper.get('[data-testid="common_dropdown_trigger"]').trigger('click');
  expect(wrapper.get('[data-testid="common_dropdown_content"]').classes()).toEqual(
    expect.arrayContaining(['common_dropdown_content_end', 'common_dropdown_content_wide']),
  );
  const remove = wrapper.get('[aria-label="Rimuovi Backup"]');
  expect(remove.text()).toBe('');
  expect(remove.attributes('title')).toBe('Rimuovi');
  expect(remove.find('[data-testid="common_icon"]').exists()).toBe(true);
  await remove.trigger('click');
  expect(remove.attributes('disabled')).toBeDefined();
  await remove.trigger('click');
  expect(request).toHaveBeenCalledExactlyOnceWith('/notifications/1', { method: 'DELETE' });
  finish();
  await flushPromises();
  expect(useNotificationsStore().unread).toBe(0);
  expect(wrapper.get('[data-testid="notification_empty"]').text()).toContain('Nessuna notifica');
  expect(wrapper.find('[aria-label="Rimuovi Backup"]').exists()).toBe(false);
  expect(open).not.toHaveBeenCalled();
  expect(wrapper.get('[data-testid="common_dropdown_trigger"]').attributes('aria-expanded')).toBe(
    'true',
  );
  wrapper.unmount();
});

it('keeps the notification and allows retrying after a failed delete', async () => {
  vi.mocked(request).mockRejectedValue(new Error('offline'));
  const wrapper = mount(NotificationDropdown);
  await wrapper.get('[data-testid="common_dropdown_trigger"]').trigger('click');
  await wrapper.get('[aria-label="Rimuovi Backup"]').trigger('click');
  await flushPromises();
  expect(wrapper.get('[role="alert"]').text()).not.toBe('');
  expect(wrapper.get('[aria-label="Rimuovi Backup"]').attributes('disabled')).toBeUndefined();
  expect(useNotificationsStore().unread).toBe(1);
  wrapper.unmount();
});

it('lists every unread notification in a menu of fixed height with the last row always in sight', async () => {
  const store = useNotificationsStore();
  store.items = Array.from({ length: 8 }, (_, index) => ({
    id: String(index),
    title: `Notice ${index}`,
    message: '',
    tone: 'info' as const,
    at: 0,
    read: false,
    source: 'system',
  }));
  const wrapper = mount(NotificationDropdown);
  await wrapper.get('[data-testid="common_dropdown_trigger"]').trigger('click');

  expect(wrapper.findAll('[data-testid^="notification_menu_"]')).toHaveLength(8);
  expect(wrapper.get('[data-testid="common_dropdown_content"]').classes()).toContain(
    'common_dropdown_content_fixed',
  );
  const footer = wrapper.get('[data-testid="notification_open_all"]').element.parentElement;
  expect(footer?.classList.contains('notification_footer')).toBe(true);
  expect(footer?.nextElementSibling).toBeNull();
  wrapper.unmount();
});

it('opens the notification application and closes itself', async () => {
  const open = vi.spyOn(useShellStore(), 'open').mockImplementation(() => undefined);
  const wrapper = mount(NotificationDropdown);
  await wrapper.get('[data-testid="common_dropdown_trigger"]').trigger('click');

  await wrapper.get('[data-testid="notification_open_all"]').trigger('click');
  expect(open).toHaveBeenCalledWith('nas-notification-manager', { query: '' });
  expect(wrapper.find('[data-testid="common_dropdown_content"]').exists()).toBe(false);

  await wrapper.get('[data-testid="common_dropdown_trigger"]').trigger('click');
  await wrapper.get('[data-testid="notification_level_success"]').trigger('click');
  await wrapper.get('[data-testid="notification_open_all"]').trigger('click');
  expect(open).toHaveBeenLastCalledWith('nas-notification-manager', { query: 'success' });
  wrapper.unmount();
});

it('filters the list by level from the icons, with their name as tooltip, until it closes', async () => {
  const notice = (id: string, tone: 'info' | 'success' | 'warning' | 'error') => ({
    id,
    title: `Notice ${id}`,
    message: '',
    tone,
    at: 0,
    read: false,
    source: 'system',
  });
  useNotificationsStore().items = [
    notice('1', 'info'),
    notice('2', 'warning'),
    notice('3', 'success'),
    ...Array.from({ length: 6 }, (_, index) => notice(`w${index}`, 'warning')),
  ];
  const wrapper = mount(NotificationDropdown);
  const trigger = wrapper.get('[data-testid="common_dropdown_trigger"]');
  await trigger.trigger('click');
  const shown = () =>
    wrapper
      .findAll('[data-testid^="notification_menu_"]')
      .map((row) => row.attributes('data-testid'));

  expect(
    ['info', 'success', 'warning', 'error'].map((level) =>
      wrapper.get(`[data-testid="notification_level_${level}"]`).attributes('title'),
    ),
  ).toEqual(['Informazioni', 'Completate', 'Avvisi', 'Errori']);
  expect(shown()).toHaveLength(9);

  await wrapper.get('[data-testid="notification_level_warning"]').trigger('click');
  expect(shown()).toEqual([
    'notification_menu_2',
    ...Array.from({ length: 6 }, (_, index) => `notification_menu_w${index}`),
  ]);

  await wrapper.get('[data-testid="notification_level_error"]').trigger('click');
  expect(shown()).toEqual([]);
  expect(wrapper.get('[data-testid="notification_level_empty"]').text()).toContain(
    'Nessuna notifica di questo livello',
  );
  expect(wrapper.find('[data-testid="notification_empty"]').exists()).toBe(false);

  await wrapper.get('[data-testid="notification_level_error"]').trigger('click');
  expect(shown()).toHaveLength(9);

  await wrapper.get('[data-testid="notification_level_success"]').trigger('click');
  expect(shown()).toEqual(['notification_menu_3']);

  await wrapper.get('[data-testid="notification_level_info"]').trigger('click');
  expect(shown()).toEqual(['notification_menu_1']);
  await trigger.trigger('click');
  await trigger.trigger('click');
  expect(wrapper.get('[data-testid="notification_level_info"]').attributes('aria-pressed')).toBe(
    'false',
  );
  expect(shown()).toHaveLength(9);
  wrapper.unmount();
});

it('leaves the levels out while there is nothing to read', async () => {
  useNotificationsStore().items = [];
  const wrapper = mount(NotificationDropdown);
  await wrapper.get('[data-testid="common_dropdown_trigger"]').trigger('click');
  expect(wrapper.find('[data-testid="notification_level_info"]').exists()).toBe(false);
  expect(wrapper.find('[data-testid="notification_empty"]').exists()).toBe(true);
  wrapper.unmount();
});
