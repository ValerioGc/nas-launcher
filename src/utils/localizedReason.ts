import { t } from '@/i18n';

/** The failures as the launcher words them, those of the package source in `packages/forge.rs`. */
const LIMIT =
  /^the forge limit on (?:anonymous )?requests stopped .+, try again (?:later|in (\d+) minutes?)( or set a token)?$/;

const REFUSALS: [RegExp, string[]][] = [
  [/ refused the token, which is invalid or expired$/, ['forgeTokenInvalid']],
  [/^the token has no permission to read /, ['forgeTokenDenied']],
  [/ cannot be read without a token$/, ['forgeTokenNeeded']],
  [/ has no release, or the token cannot see it$/, ['forgeNoRelease', 'forgeTokenBlind']],
  [/ has no release, or it is private and needs a token$/, ['forgeNoRelease', 'forgePrivate']],
  [/ is not published, or the token cannot see it$/, ['forgeNoPackage', 'forgeTokenBlind']],
  [/ is not published, or it is private and needs a token$/, ['forgeNoPackage', 'forgePrivate']],
  [/^the forge failed on .+ \(\d+\), try again later$/, ['forgeUnavailable', 'forgeLater']],
  [/^cannot reach [\w.-]+\/[\w./-]+: /, ['forgeUnreachable', 'forgeLater']],
  [/^an antivirus operation is already running$/, ['antivirusBusy']],
  [/^the installer of the encryption engine stopped$/, ['cipherInstallStopped']],
  [/^the encryption engine did not start$/, ['cipherNotStarted']],
];

/** The names of the operations of the encryption engine and the codes of its refusals. */
const ENGINE = new Map([
  ['Encrypt files', 'cipherSealTask'],
  ['Decrypt files', 'cipherOpenTask'],
  ['invalid_path', 'cipherInvalidPath'],
  ['not_a_file', 'cipherInvalidPath'],
  ['path_not_found', 'cipherPathNotFound'],
  ['access_denied', 'cipherAccessDenied'],
  ['wrong_password', 'cipherWrongPassword'],
  ['password_required', 'cipherPasswordRequired'],
  ['target_exists', 'cipherTargetExists'],
  ['damaged', 'cipherDamaged'],
  ['no_matching_key', 'cipherNoKey'],
  ['key_not_found', 'cipherNoKey'],
  ['not_active', 'cipherNotActive'],
  ['too_many_files', 'cipherTooManyFiles'],
  ['io', 'cipherDiskError'],
]);

const ENGINE_FILES = /^(\d+) of (\d+) files$/;
const ENGINE_FAILURES = /^(\d+) of (\d+) files not processed, the first because of (\w+)$/;

function engineText(reason: string) {
  const key = ENGINE.get(reason);
  if (key) {
    return t(key);
  }
  const files = ENGINE_FILES.exec(reason);
  if (files) {
    const [, done = '', total = ''] = files;
    return t('cipherFiles', { done, total });
  }
  const failures = ENGINE_FAILURES.exec(reason);
  if (!failures) {
    return '';
  }
  const [, failed = '', total = '', code = ''] = failures;
  const cause = ENGINE.get(code);
  return [t('cipherFailures', { failed, total }), cause ? t(cause) : code].join(' ');
}

function limitText(reason: string) {
  const found = LIMIT.exec(reason);
  if (!found) {
    return '';
  }
  const [, minutes, anonymous] = found;
  return [
    t('forgeLimit'),
    minutes ? t('forgeWait', { minutes }) : t('forgeLater'),
    ...(anonymous ? [t('forgeLimitToken')] : []),
  ].join(' ');
}

/** The reason in the language of the interface when it is a known one, otherwise as it came. */
export function localizedReason(reason: string) {
  const refusal = REFUSALS.find(([pattern]) => pattern.test(reason));
  return refusal
    ? refusal[1].map((key) => t(key)).join(' ')
    : engineText(reason) || limitText(reason) || reason;
}
