import { flushPromises, mount } from '@vue/test-utils';
import { beforeEach, expect, it, vi } from 'vitest';
import AccountUsername from '@/apps/nas-system-settings/components/AccountUsername.vue';
import { changeUsername } from '@/api/account';
import { confirmPassword, PasswordRefused } from '@/api/gateway';
import { setLocale, t } from '@/i18n';

vi.mock('@/api/account', () => ({
  changeUsername: vi.fn(),
  CodeRefused: class extends Error {},
  MailNotSent: class extends Error {},
}));
vi.mock('@/api/gateway', () => ({
  confirmPassword: vi.fn(),
  PasswordRefused: class extends Error {},
  LoginThrottled: class extends Error {},
}));

const account = { username: 'admin', email: null, recovery: false };

beforeEach(() => {
  setLocale('en');
  vi.clearAllMocks();
  vi.mocked(confirmPassword).mockResolvedValue('code');
});

const global = { stubs: { teleport: true, transition: false } };

async function choose(wrapper: ReturnType<typeof mount>, name: string) {
  if (!wrapper.find('[data-testid="account_new_username"]').exists()) {
    await wrapper.get('[data-testid="account_username_edit"]').trigger('click');
  }
  await wrapper.get('[data-testid="account_new_username"]').setValue(name);
}

it('shows the name with its edit button, and puts the current name in the field to edit', async () => {
  const wrapper = mount(AccountUsername, { props: { account }, global });
  expect(wrapper.get('[data-testid="account_username_value"]').text()).toBe('admin');
  expect(wrapper.find('[data-testid="account_new_username"]').exists()).toBe(false);

  await wrapper.get('[data-testid="account_username_edit"]').trigger('click');
  const field = wrapper.get<HTMLInputElement>('[data-testid="account_new_username"]');
  expect(field.element.value).toBe('admin');
  expect(wrapper.find('[data-testid="account_username_edit"]').exists()).toBe(false);

  await wrapper.get('[data-testid="account_username_cancel"]').trigger('click');
  expect(wrapper.find('[data-testid="account_new_username"]').exists()).toBe(false);
  expect(confirmPassword).not.toHaveBeenCalled();
});

it('asks for the password in a dialog on save, and changes the name once it is confirmed', async () => {
  vi.mocked(changeUsername).mockResolvedValue({ username: 'keeper', email: null, recovery: false });
  const wrapper = mount(AccountUsername, { props: { account }, global });
  await choose(wrapper, ' keeper ');
  expect(wrapper.find('[data-testid="account_username_confirm"]').exists()).toBe(false);

  await wrapper.get('form').trigger('submit');
  const dialog = wrapper.get('[data-testid="account_username_confirm"]');
  expect(dialog.text()).toContain(t('accountUsernameConfirmNote', { name: 'keeper' }));
  const confirm = wrapper.get('[data-testid="account_username_confirm_save"]');
  expect(confirm.attributes('disabled')).toBeDefined();

  await wrapper.get('[data-testid="account_username_password"]').setValue('long enough');
  await dialog.trigger('submit');
  await flushPromises();
  expect(confirmPassword).toHaveBeenCalledWith('long enough');
  expect(changeUsername).toHaveBeenCalledWith('keeper', 'code');
  expect(wrapper.emitted('changed')?.[0]).toEqual([
    { username: 'keeper', email: null, recovery: false },
  ]);
  expect(wrapper.find('[data-testid="account_username_confirm"]').exists()).toBe(false);
  expect(wrapper.find('[data-testid="account_new_username"]').exists()).toBe(false);
  expect(wrapper.text()).toContain(t('accountUsernameChanged'));
});

it('says a wrong password in the dialog and clears it', async () => {
  vi.mocked(confirmPassword).mockRejectedValue(new PasswordRefused('wrong'));
  const wrapper = mount(AccountUsername, { props: { account }, global });
  await choose(wrapper, 'keeper');
  await wrapper.get('form').trigger('submit');
  await wrapper.get('[data-testid="account_username_password"]').setValue('wrong one');
  await wrapper.get('[data-testid="account_username_confirm"]').trigger('submit');
  await flushPromises();

  expect(wrapper.get('[data-testid="account_username_confirm"]').text()).toContain(
    t('wrongAccountPassword'),
  );
  expect(
    (wrapper.get('[data-testid="account_username_password"]').element as HTMLInputElement).value,
  ).toBe('');
  expect(wrapper.emitted('changed')).toBeUndefined();
});

it('says under the field why a name cannot be taken, and keeps the save off', async () => {
  const wrapper = mount(AccountUsername, { props: { account }, global });
  await choose(wrapper, 'admin');
  expect(wrapper.text()).toContain('From 3 to 25 characters.');
  expect(wrapper.get('[data-testid="account_username_save"]').attributes('disabled')).toBeDefined();

  for (const invalid of ['ab', '1admin', 'with space']) {
    await choose(wrapper, invalid);
    expect(
      wrapper.get('[data-testid="account_username_save"]').attributes('disabled'),
      invalid,
    ).toBeDefined();
  }
  const field = wrapper.get('[data-testid="account_new_username"]');
  expect(field.attributes('aria-invalid')).toBe('true');
  expect(wrapper.get('[role="alert"]').text()).toBe(t('accountUsernameInvalid'));
  await wrapper.get('form').trigger('submit');
  expect(wrapper.find('[data-testid="account_username_confirm"]').exists()).toBe(false);

  await choose(wrapper, 'keeper');
  expect(field.attributes('aria-invalid')).toBe('false');
  expect(wrapper.find('[role="alert"]').exists()).toBe(false);
  expect(
    wrapper.get('[data-testid="account_username_save"]').attributes('disabled'),
  ).toBeUndefined();
});
