import type { DesktopBackground } from './appearance';

export type DesktopIconSize = 'small' | 'medium' | 'large' | 'xlarge';
export type ClockPlace = 'off' | 'desktop' | 'header';
export type ClockPosition = 'top' | 'bottomRight';
export type ClockFormat = 'h24' | 'h12';

/**
 * Types for general settings.
 */
export interface GeneralSettings {
  nasName: string;
  theme: 'system' | 'light' | 'dark';
  themes: { light: string; dark: string };
  language: 'it' | 'en';
  createShortcut: boolean;
  desktopIconSize: DesktopIconSize;
  clock: ClockPlace;
  clockDate: boolean;
  clockPosition: ClockPosition;
  clockFormat: ClockFormat;
  accent: string;
  background: DesktopBackground;
}
