import { describe, it, expect } from 'vitest';
import { existsSync, readFileSync } from 'node:fs';

describe('bundled fonts', () => {
  it('bundles JetBrains Mono with an @font-face', () => {
    const css = readFileSync('src/styles/fonts.css', 'utf8');
    expect(css).toMatch(/@font-face[^}]*font-family:\s*'JetBrains Mono'/);
    expect(css).toMatch(/url\(['"]?\.\.\/assets\/fonts\/JetBrainsMono\[wght\]\.woff2/);
    expect(existsSync('src/assets/fonts/JetBrainsMono[wght].woff2')).toBe(true);
    expect(existsSync('src/assets/fonts/OFL.txt')).toBe(true);
  });
});
