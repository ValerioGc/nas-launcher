/**
 * Chooses the ink that reads best over the background of the desktop, with the luminance and the
 * contrast ratio of WCAG.
 */

export const DARK_INK = '#12191f';
export const LIGHT_INK = '#f6faf8';

/** The RGB channels of `#rrggbb`, or of the `#rgb` the build shortens it to, black for the rest. */
export function channels(hex: string): [number, number, number] {
  const long = hex.trim().replace(/^#([\da-f])([\da-f])([\da-f])$/i, '#$1$1$2$2$3$3');
  const digits = /^#([\da-f]{6})$/i.exec(long)?.[1];
  if (!digits) {
    return [0, 0, 0];
  }

  const value = Number.parseInt(digits, 16);
  return [(value >> 16) & 255, (value >> 8) & 255, value & 255];
}

// Relative luminance (0 = black, 1 = white).
export function luminance(hex: string): number {
  const [red, green, blue] = channels(hex).map((channel) => {
    const ratio = channel / 255;

    return ratio <= 0.04045 ? ratio / 12.92 : ((ratio + 0.055) / 1.055) ** 2.4;
  }) as [number, number, number];

  return 0.2126 * red + 0.7152 * green + 0.0722 * blue;
}

// Contrast ratio (lighter + 0.05) / (darker + 0.05)
export function contrast(one: string, other: string): number {
  const first = luminance(one);
  const second = luminance(other);
  const lighter = Math.max(first, second);
  const darker = Math.min(first, second);

  return (lighter + 0.05) / (darker + 0.05);
}

// `top` laid over `bottom` at `alpha`, which is what a tinted background actually shows.
export function over(top: string, alpha: number, bottom: string): string {
  const weight = Math.min(1, Math.max(0, alpha));
  const front = channels(top);
  const back = channels(bottom);

  return `#${front
    .map((channel, index) =>
      Math.round(channel * weight + back[index]! * (1 - weight))
        .toString(16)
        .padStart(2, '0'),
    )
    .join('')}`;
}

export function readableInk(background: string): string {
  return contrast(LIGHT_INK, background) >= contrast(DARK_INK, background) ? LIGHT_INK : DARK_INK;
}

// A halo dense enough to outline the text where the background under it is not uniform.
export function inkShadow(ink: string): string {
  const halo = ink === LIGHT_INK ? DARK_INK : LIGHT_INK;
  return [2, 2, 5, 8].map((blur) => `0 0 ${blur}px ${halo}`).join(', ');
}
