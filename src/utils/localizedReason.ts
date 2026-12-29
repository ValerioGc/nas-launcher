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
  return refusal ? refusal[1].map((key) => t(key)).join(' ') : limitText(reason) || reason;
}
