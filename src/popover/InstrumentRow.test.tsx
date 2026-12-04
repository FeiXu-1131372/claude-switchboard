import { describe, it, expect } from 'vitest';
import { render, screen } from '@testing-library/react';
import { InstrumentColumn } from './InstrumentRow';

function hero(utilization: number | null) {
  return render(
    <InstrumentColumn
      label="5h"
      data={utilization == null ? null : { utilization, resets_at: null }}
      warnAt={75}
      dangerAt={90}
    />,
  );
}

function expectLightNumeral(el: HTMLElement) {
  // jsdom keeps custom-property references verbatim in the style declaration.
  expect(el.style.fontFamily).toBe('var(--font-numeral)');
  expect(el.style.fontWeight).toBe('var(--weight-light)');
  expect(el.style.fontVariantNumeric).toBe('tabular-nums');
}

describe('InstrumentColumn hero type', () => {
  it('draws hero numerals in the light system font with tabular figures', () => {
    hero(42);
    expectLightNumeral(screen.getByText('42'));
  });

  it('keeps the percent unit light and in the numeral font', () => {
    hero(42);
    expectLightNumeral(screen.getByText('%'));
  });

  it('draws the empty dash in the light numeral font too', () => {
    hero(null);
    expectLightNumeral(screen.getByText('—'));
  });
});
