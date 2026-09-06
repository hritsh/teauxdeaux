/**
 * Textures are a second, colour-independent axis for telling things apart. Two lists
 * that both want a blue will always look alike; a pattern separates them, and unlike
 * colour it still works if you cannot tell those two blues apart in the first place.
 */
export const TEXTURES = ['stripes', 'dots', 'grid', 'hatch', 'checks'] as const;
export type Texture = (typeof TEXTURES)[number];

export const texClass = (t: string | null | undefined) =>
  t && (TEXTURES as readonly string[]).includes(t) ? `tex-${t}` : '';
