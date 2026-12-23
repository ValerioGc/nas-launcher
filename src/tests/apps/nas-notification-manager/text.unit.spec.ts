import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, describe, expect, it } from 'vitest';
import {
  hasLog,
  noticeMessage,
  noticeParts,
  recoverableProcess,
} from '@/apps/nas-notification-manager/text';
import { useAppsStore } from '@/stores/appsStore';
import { setLocale } from '@/i18n';
import type { AppNotification } from '@/apps/nas-notification-manager/types';

const notice = (fields: Partial<AppNotification>): AppNotification => ({
  id: '1',
  title: 'Title',
  message: 'As written',
  tone: 'info',
  at: 0,
  read: false,
  source: 'system',
  ...fields,
});

beforeEach(() => {
  setActivePinia(createPinia());
  setLocale('en');
});

describe('the text of a notification', () => {
  it('splits the message around the words that open the place it names', () => {
    const parts = noticeParts(notice({ key: 'discoveryOff' }));
    expect(parts?.link).toBe('Security Center, Access section');
    expect(parts?.before).toContain('can be changed in ');
    expect(parts?.after).toBe('.');
    expect(parts?.target).toEqual({ app: 'nas-security-center', location: '?section=access' });
    expect(noticeMessage(notice({ key: 'discoveryOff' }))).toContain(
      'in Security Center, Access section.',
    );
  });

  it('offers a restart only for a process that stopped answering', () => {
    const params = { process: 'nas-file-manager', name: 'Files' };
    expect(recoverableProcess(notice({ key: 'processNotResponding', params }))).toBe(
      'nas-file-manager',
    );
    expect(recoverableProcess(notice({ key: 'appNotStarted', params }))).toBeUndefined();
    expect(
      recoverableProcess(notice({ key: 'processNotResponding', params: { process: '../x' } })),
    ).toBeUndefined();
    expect(recoverableProcess(notice({ key: 'processNotResponding' }))).toBeUndefined();
  });

  it('names a traced unit after its application or the part of the NAS it is', () => {
    useAppsStore().installed = [{ id: 'nas-file-manager', name: 'Files', info: '', system: false }];
    const values = { value: '40%', normal: '5%' };
    expect(
      noticeMessage(
        notice({ key: 'performanceRequests', params: { unit: 'nas-file-manager', ...values } }),
      ),
    ).toBe('Slow answers from Files for 40% of the requests, above the 5% threshold.');
    expect(
      noticeMessage(
        notice({ key: 'performanceUnresponsive', params: { unit: 'gateway', value: '3 min' } }),
      ),
    ).toBe('Gateway without answers for 3 min, now reachable again.');
  });

  it('has no link for a notification without a known key', () => {
    expect(noticeParts(notice({}))).toBeNull();
    expect(noticeParts(notice({ key: 'settingsSaved' }))).toBeNull();
    expect(noticeParts(notice({ key: 'toString' }))).toBeNull();
  });

  it('leaves the log to the warnings and errors that have a log file', () => {
    expect(hasLog(notice({ tone: 'info' }))).toBe(false);
    expect(hasLog(notice({ tone: 'success' }))).toBe(false);
    expect(hasLog(notice({ tone: 'warning', log: '/var/log/nas-os/a.log' }))).toBe(true);
    expect(hasLog(notice({ tone: 'error', log: '/var/log/nas-os/a.log' }))).toBe(true);
    expect(hasLog(notice({ tone: 'info', log: '/var/log/nas-os/a.log' }))).toBe(false);
    expect(hasLog(notice({ tone: 'error' }))).toBe(false);
    expect(hasLog(notice({ tone: 'warning', log: null }))).toBe(false);
  });
});
