export type ResetBlock = 'disabled' | 'noWizard' | 'noOriginalState';

export interface ResetState {
  available: boolean;
  reason?: ResetBlock | null;
  running: boolean;
  /** The reset this launcher started stopped before it removed anything. */
  failed: boolean;
}
