import { describe, expect, it } from 'vitest';
import { backgroundStyle, desktopInk } from '@/apps/nas-system-settings/background';
import { DARK_INK, LIGHT_INK } from '@/utils/contrast';
import type { DesktopBackground } from '@/apps/nas-system-settings/types/appearance';

const LIGHT_SURFACE = '#f5f7f6';
const DARK_SURFACE = '#172027';

const sample: DesktopBackground = {
  mode: 'gradient',
  image: '/wallpapers/landscape.svg',
  blur: 0,
  intensity: 40,
  color: '#258ac0',
  direction: 90,
  pattern: 'halo',
  size: 60,
};

describe('desktop backgrounds', () => {
  it.each(['halo', 'dots', 'multiple', 'linear'] as const)(
    'renders %s without external assets',
    (pattern) => {
      expect(backgroundStyle({ ...sample, pattern }).backgroundImage).toContain('gradient(');
    },
  );

  it('bounds values and refuses arbitrary image URLs', () => {
    const style = backgroundStyle({
      ...sample,
      mode: 'image',
      image: 'https://tracking.invalid/a.jpg',
      blur: 999,
      intensity: 200,
    });
    expect(style.backgroundImage).toBe('url("/wallpapers/landscape.svg")');
    expect(style.filter).toBe('blur(30px)');
    expect(style.opacity).toBe(1);
  });

  it('does not inject malformed colors into CSS', () => {
    expect(
      backgroundStyle({ ...sample, color: 'red);url(https://bad)' }).backgroundImage,
    ).not.toContain('bad');
  });
});

describe('desktop inks', () => {
  const inks = (
    background: Partial<DesktopBackground>,
    surface: string,
    clock: 'top' | 'bottomRight' = 'top',
  ) => {
    const found = desktopInk({ ...sample, ...background }, surface, clock);
    return [found.labels.ink, found.clock.ink];
  };

  it('follows the theme over a light tint', () => {
    expect(inks({}, LIGHT_SURFACE)).toEqual([DARK_INK, DARK_INK]);
    expect(inks({}, DARK_SURFACE)).toEqual([LIGHT_INK, LIGHT_INK]);
  });

  it('follows the image and not the theme when the image covers it', () => {
    const image = { mode: 'image', intensity: 100 } as const;
    expect(inks({ ...image, image: '/wallpapers/aurora.svg' }, LIGHT_SURFACE)).toEqual([
      LIGHT_INK,
      LIGHT_INK,
    ]);
    expect(inks({ ...image, image: '/wallpapers/shapes.svg' }, DARK_SURFACE)).toEqual([
      DARK_INK,
      DARK_INK,
    ]);
    expect(
      inks({ ...image, image: '/wallpapers/aurora.svg', intensity: 10 }, LIGHT_SURFACE),
    ).toEqual([DARK_INK, DARK_INK]);
  });

  it('gives the clock the ink of the place where it is', () => {
    const fade = {
      pattern: 'linear',
      color: '#101010',
      direction: 135,
      intensity: 100,
    } as const;
    expect(inks(fade, LIGHT_SURFACE)[0]).toBe(LIGHT_INK);
    expect(inks(fade, LIGHT_SURFACE, 'bottomRight')).toEqual([LIGHT_INK, DARK_INK]);
  });

  it.each(['stripes', 'dots', 'rings', 'grid'] as const)(
    'reads over the theme between the lines of %s',
    (pattern) => {
      const tint = { pattern, color: '#101010', intensity: 100 };
      expect(inks(tint, LIGHT_SURFACE, 'bottomRight')).toEqual([DARK_INK, DARK_INK]);
    },
  );

  it.each(['halo', 'multiple'] as const)('reads inside and outside the spots of %s', (pattern) => {
    const spot = {
      pattern,
      color: '#101010',
      intensity: 100,
      size: 60,
      direction: 270,
    };
    expect(inks(spot, LIGHT_SURFACE)[1]).toBe(LIGHT_INK);
    expect(inks({ ...spot, size: 10 }, LIGHT_SURFACE, 'bottomRight')[1]).toBe(DARK_INK);
  });
});
