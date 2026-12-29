import { t } from '@/i18n';
import { localizedReason } from '@/utils/localizedReason';
import type { UserTask } from '@/types/widgets/tasks';

/** The operations of the launcher itself, whose detail is a step such as `unpack:clamav` */
const NAMES: Record<string, string> = {
  'antivirus-install': 'antivirusInstallTask',
  'antivirus-update': 'antivirusUpdateTask',
  'antivirus-scan': 'antivirusScanTask',
  'cipher-install': 'cipherInstallTask',
};

const STEPS: Record<string, string> = {
  download: 'antivirusStepDownload',
  unpack: 'antivirusStepUnpack',
  configure: 'antivirusStepConfigure',
  signatures: 'antivirusStepSignatures',
  verify: 'antivirusStepVerify',
  settings: 'antivirusStepSettings',
  scanned: 'antivirusStepScanned',
  interrupted: 'antivirusStepInterrupted',
  downloading: 'cipherStepDownload',
  installing: 'cipherStepInstall',
  installed: 'cipherStepInstalled',
};

export function taskName(task: Pick<UserTask, 'id' | 'name'>) {
  const key = NAMES[task.id];
  return key ? t(key) : localizedReason(task.name);
}

export function taskDetail(task: Pick<UserTask, 'id' | 'detail'>) {
  const [kind = '', name = ''] = task.detail.split(':', 2);
  const key = NAMES[task.id] && STEPS[kind];
  return key ? t(key, { name }).trimEnd() : localizedReason(task.detail);
}
