import { createPinia, setActivePinia } from 'pinia';
import { beforeEach, describe, expect, it } from 'vitest';
import {
  hasLog,
  noticeMessage,
  noticeParts,
  noticeTitle,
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

  it('explains a known reason in the language of the interface', () => {
    const reason = 'the forge limit on requests stopped a/b, try again in 9 minutes';
    expect(noticeMessage(notice({ key: 'taskFailed', params: { name: 'Music', reason } }))).toBe(
      'Operation “Music” not completed. The request limit of the package source has been reached. Try again in 9 min.',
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

  it('says in plain words why an update failed, when, and which version runs', () => {
    setLocale('it');
    const rolledBack = notice({
      key: 'launcherRolledBack',
      params: { stage: 'updateAfterRestart', cause: 'updateLauncher', version: '0.9.14' },
    });
    expect(noticeMessage(rolledBack)).toBe(
      'Aggiornamento non riuscito dopo il riavvio, il launcher non risponde. È stata ripristinata la versione precedente (0.9.14).',
    );
    const refused = notice({ key: 'launcherUpdateFailed', params: { cause: 'updateSpace' } });
    expect(noticeMessage(refused)).toBe(
      'Aggiornamento non avviato, lo spazio libero non basta per il backup. Nessuna modifica applicata.',
    );
  });

  it('gives the start and the length of a network outage', () => {
    const restored = notice({
      key: 'networkRestored',
      params: { downAt: String(Date.UTC(2026, 11, 23, 21, 45)), minutes: '13' },
    });
    expect(noticeMessage(restored)).toMatch(
      /^Connection available again\. Outage started on .*26.*, lasting 13 min\.$/,
    );
    expect(noticeMessage(notice({ key: 'networkNoRouter' }))).toContain(
      'No network link or no address received from the router',
    );
  });

  it('names the disk of the system and opens the antivirus from old signatures', () => {
    const low = notice({ key: 'diskSpaceLow', params: { disk: 'systemDisk', percent: '91' } });
    expect(noticeMessage(low)).toBe('91% of the space on the system disk is in use.');
    const old = notice({
      key: 'antivirusOutdated',
      params: { updatedAt: String(Date.UTC(2026, 11, 10)) },
    });
    expect(noticeMessage(old)).toMatch(/last updated on .*26/);
    expect(noticeParts(old)?.target).toEqual({ app: 'nas-antivirus' });
  });

  it('says where the updates are and opens their section of the settings', () => {
    setLocale('it');
    const updates = (areas: string) =>
      notice({ key: 'updatesAvailable', params: { count: '7', security: '2', areas } });
    expect(noticeTitle(updates('system'))).toBe('Aggiornamenti da installare (7)');
    expect(noticeMessage(updates('nas,systemSecurity'))).toBe(
      'Nuove versioni disponibili per componenti del NAS e pacchetti di sistema (anche di sicurezza). L’installazione si esegue dalla sezione Aggiornamenti delle Impostazioni.',
    );
    expect(noticeParts(updates('system'))?.target).toEqual({
      app: 'nas-system-settings',
      query: 'updates',
    });
  });

  it('names one application to update, and only counts them when they are more', () => {
    setLocale('it');
    const updates = (count: string, apps: string) =>
      noticeMessage(notice({ key: 'appUpdatesAvailable', params: { count, apps } }));
    expect(updates('1', 'Musica')).toBe(
      'Nuova versione di Musica installabile dal Gestore applicazioni.',
    );
    expect(updates('3', 'Musica, Email, File')).toBe(
      'Sono disponibili aggiornamenti per 3 applicazioni.',
    );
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
