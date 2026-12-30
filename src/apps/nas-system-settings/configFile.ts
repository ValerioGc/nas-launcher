import type { ConfigContent, LauncherConfig } from './types/config';

const FORMAT = 'nas-os-config-encrypted';
const CLEAR_FORMAT = 'nas-os-config';
const VERSION = 1;
const ITERATIONS = 600_000;

interface EncryptedFile {
  format: typeof FORMAT;
  version: number;
  kdf: { name: 'PBKDF2'; hash: 'SHA-256'; iterations: number; salt: string };
  cipher: { name: 'AES-GCM'; iv: string };
  data: string;
}

export class NotAConfigFile extends Error {}

export class WrongFilePassword extends Error {}

function toBase64(bytes: Uint8Array) {
  let text = '';
  for (const byte of bytes) {
    text += String.fromCodePoint(byte);
  }
  return btoa(text);
}

function fromBase64(text: string): Uint8Array<ArrayBuffer> {
  return Uint8Array.from(atob(text), (character) => character.codePointAt(0) ?? 0);
}

function header(version: number) {
  return new TextEncoder().encode(`${FORMAT}:${version}`);
}

async function keyFor(password: string, salt: Uint8Array<ArrayBuffer>, iterations: number) {
  const material = await crypto.subtle.importKey(
    'raw',
    new TextEncoder().encode(password),
    'PBKDF2',
    false,
    ['deriveKey'],
  );
  return crypto.subtle.deriveKey(
    { name: 'PBKDF2', hash: 'SHA-256', salt, iterations },
    material,
    { name: 'AES-GCM', length: 256 },
    false,
    ['encrypt', 'decrypt'],
  );
}

async function encryptConfig(value: ConfigContent, password: string): Promise<string> {
  const salt = crypto.getRandomValues(new Uint8Array(16));
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const key = await keyFor(password, salt, ITERATIONS);
  const data = await crypto.subtle.encrypt(
    { name: 'AES-GCM', iv, additionalData: header(VERSION) },
    key,
    new TextEncoder().encode(JSON.stringify(value)),
  );
  const file: EncryptedFile = {
    format: FORMAT,
    version: VERSION,
    kdf: { name: 'PBKDF2', hash: 'SHA-256', iterations: ITERATIONS, salt: toBase64(salt) },
    cipher: { name: 'AES-GCM', iv: toBase64(iv) },
    data: toBase64(new Uint8Array(data)),
  };
  return `${JSON.stringify(file, null, 2)}\n`;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function json(text: string): unknown {
  try {
    return JSON.parse(text);
  } catch {
    throw new NotAConfigFile('not JSON');
  }
}

function content(value: unknown): ConfigContent {
  if (!isRecord(value) || !isRecord(value.config) || value.config.format !== CLEAR_FORMAT) {
    throw new NotAConfigFile('no configuration inside');
  }
  return value as unknown as ConfigContent;
}

function encrypted(file: unknown): EncryptedFile {
  if (
    !isRecord(file) ||
    file.format !== FORMAT ||
    typeof file.version !== 'number' ||
    file.version > VERSION ||
    !isRecord(file.kdf) ||
    typeof file.kdf.salt !== 'string' ||
    typeof file.kdf.iterations !== 'number' ||
    file.kdf.iterations < 1 ||
    !isRecord(file.cipher) ||
    typeof file.cipher.iv !== 'string' ||
    typeof file.data !== 'string'
  ) {
    throw new NotAConfigFile('not an exported configuration');
  }
  return file as unknown as EncryptedFile;
}

async function decryptConfig(file: EncryptedFile, password: string): Promise<ConfigContent> {
  let clear: ArrayBuffer;
  try {
    const key = await keyFor(password, fromBase64(file.kdf.salt), file.kdf.iterations);
    clear = await crypto.subtle.decrypt(
      { name: 'AES-GCM', iv: fromBase64(file.cipher.iv), additionalData: header(file.version) },
      key,
      fromBase64(file.data),
    );
  } catch {
    throw new WrongFilePassword('the file does not open with this password');
  }
  return content(json(new TextDecoder().decode(clear)));
}

export function writeConfig(value: ConfigContent, password = ''): Promise<string> {
  return password
    ? encryptConfig(value, password)
    : Promise.resolve(`${JSON.stringify(value, null, 2)}\n`);
}

/** Refuses a text that is not a configuration before any password is asked. */
export function isEncrypted(text: string): boolean {
  const file = json(text);
  if (isRecord(file) && file.format === FORMAT) {
    return true;
  }
  content(file);
  return false;
}

/** The launcher checks the settings inside at the import. */
export async function readConfig(text: string, password = ''): Promise<ConfigContent> {
  const file = json(text);
  return isRecord(file) && file.format === FORMAT
    ? decryptConfig(encrypted(file), password)
    : content(file);
}

const held = (settings: Record<string, unknown> | undefined) =>
  Object.entries(settings ?? {}).filter(([, value]) => value !== null);

/** The applications with settings in the file. */
export function appsInside(config: LauncherConfig): string[] {
  return [...held(config.apps), ...held(config.appSettings)].map(([id]) => id);
}

/** The configuration with the settings of those applications only. */
export function withApps(config: LauncherConfig, chosen: string[]): LauncherConfig {
  const kept = { ...config };
  for (const field of ['apps', 'appSettings'] as const) {
    if (config[field]) {
      kept[field] = Object.fromEntries(held(config[field]).filter(([id]) => chosen.includes(id)));
    }
  }
  return kept;
}

export function configFileName(now = new Date()) {
  return `nas-os-config-${now.toISOString().slice(0, 10)}.json`;
}

export function saveConfigFile(text: string, name = configFileName()) {
  const url = URL.createObjectURL(new Blob([text], { type: 'application/json' }));
  const link = document.createElement('a');
  link.href = url;
  link.download = name;
  link.click();
  URL.revokeObjectURL(url);

  return name;
}
