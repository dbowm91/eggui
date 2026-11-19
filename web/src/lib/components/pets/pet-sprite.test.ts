import { describe, expect, it } from 'vitest';
import { render } from '@testing-library/svelte';
import PetSprite from './PetSprite.svelte';
import { chickenTopHat, type AtlasSprite } from '../../pets/sprites';

const pigeon: AtlasSprite = {
  kind: 'atlas',
  id: 'pigeon',
  name: 'Pigeon',
  description: '',
  src: '/assets/pigeon.png',
  origin: 'bundled'
};

describe('the pet sprite', () => {
  it('draws a pet that is pixel art as rectangles', () => {
    const { container } = render(PetSprite, { props: { sprite: chickenTopHat } });
    const svg = container.querySelector('svg');
    expect(svg).toBeTruthy();
    expect(svg?.querySelectorAll('rect').length).toBeGreaterThan(0);
  });

  it('draws a pet that is a sheet as the picture of the sheet', () => {
    const { container } = render(PetSprite, { props: { sprite: pigeon } });
    const cell = container.querySelector('.pet-sprite--atlas') as HTMLElement;
    expect(cell).toBeTruthy();
    // The picture has to be named: a cell with no sheet behind it is a hole
    // in the screen rather than a pet.
    expect(cell.getAttribute('style')).toContain('background-image: url("/assets/pigeon.png")');
    expect(cell.getAttribute('style')).toContain('background-position');
    expect(cell.getAttribute('style')).toContain('background-size');
  });

  it('keeps the shape of the cell when it draws the sheet', () => {
    const { container } = render(PetSprite, { props: { sprite: pigeon, size: 72 } });
    const style = (container.querySelector('.pet-sprite--atlas') as HTMLElement).getAttribute('style') ?? '';
    const width = Number(style.match(/width: ([\d.]+)px/)?.[1]);
    const height = Number(style.match(/height: ([\d.]+)px/)?.[1]);
    // The cell of the format is taller than it is wide, and the pet is drawn
    // as tall as the box allows: a bird is not stretched to be a square.
    expect(Math.round(height)).toBe(72);
    expect(width).toBeLessThan(72);
    expect(width).toBeGreaterThan(60);
  });

  it('says what the pet is, when it is named', () => {
    const { container } = render(PetSprite, { props: { sprite: pigeon, label: 'Pigeon' } });
    const cell = container.querySelector('.pet-sprite--atlas') as HTMLElement;
    expect(cell.getAttribute('role')).toBe('img');
    expect(cell.getAttribute('aria-label')).toBe('Pigeon');
  });
});
