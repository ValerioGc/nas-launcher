import { beforeEach, expect, it } from 'vitest';
import { setLocale } from '@/i18n';
import { failureMessage } from '@/utils/failureMessage';
import { localizedReason } from '@/utils/localizedReason';

beforeEach(() => setLocale('it'));

const ANONYMOUS = 'the forge limit on anonymous requests stopped a/b, try again';

it.each([
  [
    `${ANONYMOUS} in 9 minutes or set a token`,
    'Raggiunto il limite di richieste all’origine dei pacchetti. Riprovare tra 9 min. Con un token il limite è più alto.',
  ],
  [
    `${ANONYMOUS} in 1 minute or set a token`,
    'Raggiunto il limite di richieste all’origine dei pacchetti. Riprovare tra 1 min. Con un token il limite è più alto.',
  ],
  [
    'the forge limit on requests stopped a/b, try again later',
    'Raggiunto il limite di richieste all’origine dei pacchetti. Riprovare più tardi.',
  ],
  [
    'the forge limit on requests stopped the package, try again in 2 minutes',
    'Raggiunto il limite di richieste all’origine dei pacchetti. Riprovare tra 2 min.',
  ],
])('explains the request limit in the language of the interface', (reason, text) => {
  expect(localizedReason(reason)).toBe(text);
  expect(failureMessage(new Error(reason))).toBe(text);
});

it.each([
  ['Encrypt files', 'Cifratura di file'],
  ['access_denied', 'Il motore di cifratura non ha accesso al file o alla cartella.'],
  ['2 of 5 files', '2 file su 5'],
  [
    '1 of 2 files not processed, the first because of target_exists',
    '1 file su 2 non elaborati. Esiste già un file con lo stesso nome.',
  ],
  ['1 of 2 files not processed, the first because of pgp', '1 file su 2 non elaborati. pgp'],
  ['the encryption engine did not start', 'Il motore di cifratura non si è avviato.'],
  [
    'the installer of the encryption engine stopped',
    'L’installazione del motore di cifratura si è interrotta.',
  ],
  ['a/b refused the token, which is invalid or expired', 'Il token non è valido o è scaduto.'],
  [
    'an antivirus operation is already running',
    'Operazione dell’antivirus in corso. Riprovare al termine.',
  ],
  [
    'the token has no permission to read the package',
    'Il token non ha i permessi di lettura sul repository.',
  ],
  ['a/b cannot be read without a token', 'Il repository è accessibile solo con un token.'],
  [
    'a/b has no release, or the token cannot see it',
    'Nessuna release disponibile. Il token potrebbe non avere accesso al repository.',
  ],
  [
    'a/b has no release, or it is private and needs a token',
    'Nessuna release disponibile. Un repository privato richiede un token.',
  ],
  [
    'the package is not published, or the token cannot see it',
    'Pacchetto non pubblicato. Il token potrebbe non avere accesso al repository.',
  ],
  [
    'the package is not published, or it is private and needs a token',
    'Pacchetto non pubblicato. Un repository privato richiede un token.',
  ],
  [
    'the forge failed on a/b (503), try again later',
    'L’origine dei pacchetti non è al momento disponibile. Riprovare più tardi.',
  ],
  [
    'cannot reach a/b: error sending request',
    'Impossibile raggiungere l’origine dei pacchetti. Riprovare più tardi.',
  ],
])('explains why the package source refused with %s', (reason, text) => {
  expect(localizedReason(reason)).toBe(text);
});

it('follows the language and leaves any other reason as it came', () => {
  setLocale('en');
  expect(localizedReason(`${ANONYMOUS} later or set a token`)).toBe(
    'The request limit of the package source has been reached. Try again later. A token raises the limit.',
  );
  expect(localizedReason('the release has no asset')).toBe('the release has no asset');
});
