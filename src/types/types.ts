import type { Component } from 'vue';

export type Locale = 'it' | 'en';

export interface InstalledApp {
  id: string;
  name: string;
  info: string;
  system: boolean;
  icon?: string;
  category?: string | null;
}

/** `fullscreen` fills the area under the top bar, `modal` overlays the desktop. */
export type AppPresentation = 'fullscreen' | 'modal';

/** Compiled into the launcher, or served by its own process in an iframe. */
export type AppSource =
  { kind: 'internal'; component: Component } | { kind: 'external'; url: string };

export interface AppEntry {
  label: string;
  presentation: AppPresentation;
  icon: string;
  source: AppSource;
}

export interface ShellApp extends InstalledApp {
  entry: AppEntry;
}

export interface DesktopShortcut {
  kind: 'app' | 'folder';
  target: string;
  name: string | null;
  position: number;
}

export interface DesktopItem {
  key: string;
  kind: 'app' | 'folder';
  target: string;
  name: string;
  icon: string;
  available: boolean;
}

export interface MenuFolder {
  id: string;
  name: string;
}

export interface WidgetSettings {
  pollingSeconds: number;
}

export type SystemCommand = 'restart' | 'shutdown' | 'logout';

/** Operations a restart would interrupt, by name, and jobs of root it has to wait for. */
export interface PowerBusy {
  tasks: string[];
  jobs: string[];
}

export interface SystemAction {
  id: SystemCommand;
  icon: string;
}

export type AlertTone = 'info' | 'success' | 'warning' | 'error';

// A step the launcher runs once the wizard has configured the NAS.
export interface SetupStep {
  id: string;
  kind: 'app';
  name: string;
  state: 'pending' | 'running' | 'done' | 'failed';
  detail: string;
}

// `completed` once the wizard has configured the NAS, `ready` once the steps that follow are done.
export interface SetupState {
  completed: boolean;
  ready: boolean;
  steps: SetupStep[];
}

export type SetupPhase = 'unconfigured' | 'preparing' | 'ready';

export type Theme = 'system' | 'light' | 'dark';

// How many refused sign-ins lock an address, and for how many minutes. The gateway keeps it.
export interface SignInPolicy {
  enabled: boolean;
  attempts: number;
  lockMinutes: number;
}

export type LoginResult =
  | { success: true; username: string }
  | {
      success: false;
      code: 'invalid_input' | 'refused' | 'throttled' | 'busy' | 'unavailable';
      message: string;
    };

// Every message declares `nas: 1`, any other does not belong to this protocol.
export const APP_PROTOCOL = 1;

export interface AppContext {
  app: string;
  nasName: string;
  theme: string;
  accent: string;
  locale: string;
  palette: Record<ThemeRole, string>;
  /** In percent, only while the desktop shows through the windows. */
  windowOpacity?: number;
}

// The roles of the colours of a theme, as an application's `--nas-<role>` tokens name them.
export type ThemeRole =
  'background' | 'foreground' | 'surface' | 'sunken' | 'hover' | 'border' | 'muted';

export interface DescribedNotification {
  id: string;
  title: string;
  message: string;
  source: string;
}

// `url` is the download address of the provider, absent for a folder.
export interface PickedFile {
  name: string;
  path: string;
  url?: string;
}

export interface NetworkDisk {
  name: string;
  mount: string;
  source: string | null;
  readOnly: boolean;
}

export type ShellMessage =
  | { nas: typeof APP_PROTOCOL; type: 'context'; context: AppContext }
  | { nas: typeof APP_PROTOCOL; type: 'described'; notifications: DescribedNotification[] }
  | {
      nas: typeof APP_PROTOCOL;
      type: 'shortcut-result';
      requestId: string;
      success: boolean;
      error?: string;
    }
  | {
      nas: typeof APP_PROTOCOL;
      type: 'pick-files-result';
      requestId: string;
      files: PickedFile[];
      cancelled: boolean;
      error?: string;
    }
  | {
      nas: typeof APP_PROTOCOL;
      type: 'initialize-disk-result';
      requestId: string;
      success: boolean;
      taskId?: string;
      error?: string;
    }
  | {
      nas: typeof APP_PROTOCOL;
      type: 'rename-disk-result';
      requestId: string;
      success: boolean;
      error?: string;
    }
  | {
      nas: typeof APP_PROTOCOL;
      type:
        | 'smart-disk-result'
        | 'network-disks-result'
        | 'power-schedule-result'
        | DiagnosticReply
        | AccessReply
        | DiskReply
        | SystemMonitorReply;
      requestId: string;
      success: boolean;
      data?: unknown;
      error?: string;
    };

export type DiagnosticRequest = 'diagnostics' | 'diagnostic-log' | 'remove-diagnostic';
export type DiagnosticReply = `${DiagnosticRequest}-result`;

export type DiskRequest =
  | 'disk-inventory'
  | 'disk-encryption'
  | 'disk-security'
  | 'disk-crypt'
  | 'smb-disks'
  | 'smb-disk'
  | 'cloud-disks'
  | 'cloud-disk'
  | 'cloud-usage'
  | 'eject-disk'
  | 'mount-disk'
  | 'disk-locks'
  | 'lock-disk';
export type DiskReply = `${DiskRequest}-result`;

export type SecurityDeviceRequest =
  | 'mtls-state'
  | 'save-mtls'
  | 'devices'
  | 'add-device'
  | 'update-device'
  | 'renew-device'
  | 'revoke-device'
  | 'remove-device';

export type SecurityCertificateRequest =
  | 'https-settings'
  | 'save-https-settings'
  | 'certificate'
  | 'save-certificate-names'
  | 'renew-certificate'
  | 'upload-certificate'
  | 'remove-custom-certificate';

export type AntivirusRequest =
  | 'antivirus-status'
  | 'antivirus-enable'
  | 'antivirus-settings'
  | 'antivirus-scan'
  | 'antivirus-quarantine'
  | 'antivirus-restore'
  | 'antivirus-delete'
  | 'antivirus-forget'
  | 'antivirus-update';

export type CipherRequest =
  | 'cipher-status'
  | 'cipher-install'
  | 'cipher-enable'
  | 'cipher-remove'
  | 'cipher-activate'
  | 'cipher-check-recovery'
  | 'cipher-recovery-key-file'
  | 'cipher-key-file'
  | 'cipher-change-password'
  | 'cipher-rule-keys'
  | 'cipher-remove-rule-key';

export type AccessRequest =
  | SecurityDeviceRequest
  | SecurityCertificateRequest
  | AntivirusRequest
  | CipherRequest
  | 'access-settings'
  | 'save-access-settings'
  | 'discovery-settings'
  | 'discovery-status'
  | 'save-discovery-settings'
  | 'ssh-status'
  | 'enable-ssh'
  | 'disable-ssh'
  | 'access-rules'
  | 'add-access-rule'
  | 'remove-access-rule'
  | 'access-restriction'
  | 'save-access-restriction'
  | 'sign-in-policy'
  | 'save-sign-in-policy'
  | 'refused-sign-ins';
export type AccessReply = `${AccessRequest}-result`;

export type SystemMonitorRequest =
  | 'system-telemetry'
  | 'process-action'
  | 'performance'
  | 'performance-unit'
  | 'performance-settings'
  | 'performance-service'
  | 'performance-watchdog'
  | 'performance-clear';
export type SystemMonitorReply = `${SystemMonitorRequest}-result`;

export interface RefusedSignIn {
  id: string;
  at: number;
  from: string;
  field: string;
}

export type AppMessage =
  | { nas: typeof APP_PROTOCOL; type: 'ready' }
  | {
      nas: typeof APP_PROTOCOL;
      type: 'notify';
      title: string;
      message?: string;
      tone?: AlertTone;
      log?: string;
    }
  | { nas: typeof APP_PROTOCOL; type: 'open'; app: string; location?: string }
  | { nas: typeof APP_PROTOCOL; type: 'open-https' }
  | { nas: typeof APP_PROTOCOL; type: 'describe'; notifications: unknown }
  | { nas: typeof APP_PROTOCOL; type: 'shortcut'; requestId: string; path: string; name: string }
  | {
      nas: typeof APP_PROTOCOL;
      type: 'pick-files';
      requestId: string;
      multiple?: boolean;
      extensions?: string[];
      directory?: string;
      folder?: boolean;
    }
  | { nas: typeof APP_PROTOCOL; type: 'network-disks'; requestId: string }
  | { nas: typeof APP_PROTOCOL; type: 'power-schedule'; requestId: string }
  | {
      nas: typeof APP_PROTOCOL;
      type: 'initialize-disk';
      requestId: string;
      device: string;
      label: string;
      identity: string;
    }
  | {
      nas: typeof APP_PROTOCOL;
      type: 'rename-disk';
      requestId: string;
      device: string;
      label: string;
    }
  | {
      nas: typeof APP_PROTOCOL;
      type: 'smart-disk';
      requestId: string;
      device: string;
    }
  | {
      nas: typeof APP_PROTOCOL;
      type: DiagnosticRequest;
      requestId: string;
      notification?: string;
    }
  | {
      nas: typeof APP_PROTOCOL;
      type: DiskRequest;
      requestId: string;
      kind?: unknown;
      request?: unknown;
      device?: unknown;
      uuid?: unknown;
      locked?: unknown;
    }
  | { nas: typeof APP_PROTOCOL; type: AccessRequest; requestId: string; payload?: unknown }
  | {
      nas: typeof APP_PROTOCOL;
      type: SystemMonitorRequest;
      requestId: string;
      payload?: unknown;
    };

export interface TableColumn<T> {
  key: keyof T & string;
  label: string;
  sortable?: boolean;
  class?: string;
}

export type ExternalDisk = import('@/types/api').components['schemas']['ExternalDisk'];

// `email` is the verified recovery address, `recovery` whether a code mailed to it may reset the
// password.
export interface AccountInfo {
  username: string;
  email: string | null;
  recovery: boolean;
}

export interface MailStatus {
  installed: boolean;
  sender: boolean;
}

/** The device comes from the certificate of the TLS handshake, never from the page. */
export interface GatewayLogin {
  username: string;
  device: string | null;
}

export interface DiskPayload {
  kind?: unknown;
  request?: unknown;
  device?: unknown;
  uuid?: unknown;
  locked?: unknown;
  id?: unknown;
}
