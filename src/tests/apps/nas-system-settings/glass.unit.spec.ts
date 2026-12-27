import { globSync, readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { backgroundExtremes, WALLPAPERS } from '@/apps/nas-system-settings/background';
import { windowOpacity } from '@/apps/nas-system-settings/glass';
import type { DesktopBackground } from '@/apps/nas-system-settings/types/appearance';
import { contrast, over } from '@/utils/contrast';

type Tokens = Record<string, string>;

function tokens(source: string): Tokens {
  return Object.fromEntries(
    [...source.matchAll(/--([\w-]+): (#[\da-f]{6});/g)].map((found) => [found[1]!, found[2]!]),
  );
}

const [dark, light] = readFileSync('src/styles/theme.scss', 'utf8')
  .split(":root[data-theme='light']")
  .map(tokens) as [Tokens, Tokens];
const THEMES: [string, Tokens][] = [
  ['dark', dark],
  ['light', light],
  ...globSync('src/styles/themes/*/*.scss').map((file): [string, Tokens] => [
    file,
    { ...(file.includes('/dark/') ? dark : light), ...tokens(readFileSync(file, 'utf8')) },
  ]),
];

const sample: DesktopBackground = {
  mode: 'image',
  image: WALLPAPERS[0].file,
  blur: 0,
  intensity: 35,
  color: '#258ac0',
  direction: 135,
  pattern: 'multiple',
  size: 60,
};
const BACKGROUNDS = [35, 100].flatMap((intensity) => [
  ...WALLPAPERS.map((wallpaper) => ({ ...sample, intensity, image: wallpaper.file })),
  { ...sample, intensity, mode: 'gradient' as const },
  { ...sample, intensity, mode: 'gradient' as const, color: '#ffffff' },
  { ...sample, intensity, mode: 'gradient' as const, color: '#000000' },
]);

function coloursOf(theme: Tokens, background: DesktopBackground) {
  const inks = Object.keys(theme).filter(
    (name) => name.startsWith('status-') || ['theme-foreground', 'surface-muted'].includes(name),
  );
  return {
    surfaces: [theme['theme-background']!, theme.surface!],
    inks: inks.map((name) => theme[name]!),
    behind: backgroundExtremes(background, theme['theme-background']!),
  };
}

describe('window opacity', () => {
  it.each(THEMES)('keeps the texts of %s readable over every background', (_name, theme) => {
    for (const background of BACKGROUNDS) {
      const colours = coloursOf(theme, background);
      const opacity = windowOpacity(100, colours);
      expect(opacity).toBeGreaterThanOrEqual(50);
      expect(opacity).toBeLessThan(97);
      for (const surface of colours.surfaces) {
        for (const behind of colours.behind) {
          const shown = over(surface, opacity / 100, behind);
          for (const ink of colours.inks) {
            expect(contrast(ink, shown)).toBeGreaterThanOrEqual(4.5);
          }
        }
      }
    }
  });

  it('goes from the plain window to the limit, never past it', () => {
    const colours = coloursOf(dark, sample);
    expect(windowOpacity(0, colours)).toBe(92);
    expect(windowOpacity(50, colours)).toBe(71);
    expect(windowOpacity(100, colours)).toBe(50);
    expect(windowOpacity(400, colours)).toBe(50);
  });

  it('stays opaque where no text would be readable', () => {
    expect(
      windowOpacity(100, { surfaces: ['#777777'], inks: ['#888888'], behind: ['#000000'] }),
    ).toBe(100);
  });
});
