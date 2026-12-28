import { t } from '@/i18n';
import { localizedReason } from './localizedReason';

export function failureMessage(reason: unknown) {
  return reason instanceof Error && reason.message
    ? localizedReason(reason.message)
    : t('requestFailed');
}
