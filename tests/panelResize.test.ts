import { describe, expect, test } from 'bun:test';
import {
  clampPanelWidth,
  computeDragWidth,
  computeKeyResizeWidth,
  computeSplitLayout,
  loadPanelWidth,
  savePanelWidth
} from '../src/lib/panelResize';

describe('panelResize utilities', () => {
  test('clampPanelWidth rounds and clamps within [min, max]', () => {
    expect(clampPanelWidth(250.4, 180, 480)).toBe(250);
    expect(clampPanelWidth(250.6, 180, 480)).toBe(251);
    expect(clampPanelWidth(100, 180, 480)).toBe(180);
    expect(clampPanelWidth(600, 180, 480)).toBe(480);
    // When max is omitted, only the lower bound is enforced
    expect(clampPanelWidth(1800, 280)).toBe(1800);
    expect(clampPanelWidth(100, 280)).toBe(280);
    // When max < min, falls back to min
    expect(clampPanelWidth(200, 280, 200)).toBe(280);
    expect(clampPanelWidth(Number.NaN, 180, 480)).toBe(180);
  });

  test('computeDragWidth handles left and right side panels and clamps bounds', () => {
    // Left sidebar: dragging right (+deltaX) grows, left (-deltaX) shrinks
    expect(computeDragWidth(248, 52, 'left', 180, 480)).toBe(300);
    expect(computeDragWidth(248, -48, 'left', 180, 480)).toBe(200);
    expect(computeDragWidth(248, -200, 'left', 180, 480)).toBe(180);
    expect(computeDragWidth(248, 400, 'left', 180, 480)).toBe(480);

    // Right drawer: dragging left (-deltaX) grows, right (+deltaX) shrinks
    expect(computeDragWidth(360, -100, 'right', 280, 960)).toBe(460);
    expect(computeDragWidth(360, 40, 'right', 280, 960)).toBe(320);
    expect(computeDragWidth(360, 200, 'right', 280, 960)).toBe(280);
    expect(computeDragWidth(360, -900, 'right', 280, 960)).toBe(960);
  });

  test('computeKeyResizeWidth supports arrows, shift+arrows, Home, End, Enter', () => {
    // Left panel
    expect(computeKeyResizeWidth(248, 'ArrowRight', false, 'left', 180, 480, 248)).toBe(264);
    expect(computeKeyResizeWidth(248, 'ArrowLeft', false, 'left', 180, 480, 248)).toBe(232);
    expect(computeKeyResizeWidth(248, 'ArrowRight', true, 'left', 180, 480, 248)).toBe(296);
    expect(computeKeyResizeWidth(248, 'ArrowLeft', true, 'left', 180, 480, 248)).toBe(200);
    expect(computeKeyResizeWidth(248, 'Home', false, 'left', 180, 480, 248)).toBe(180);
    expect(computeKeyResizeWidth(248, 'End', false, 'left', 180, 480, 248)).toBe(480);
    expect(computeKeyResizeWidth(340, 'Enter', false, 'left', 180, 480, 248)).toBe(248);

    // Right panel
    expect(computeKeyResizeWidth(360, 'ArrowLeft', false, 'right', 280, 960, 360)).toBe(376);
    expect(computeKeyResizeWidth(360, 'ArrowRight', false, 'right', 280, 960, 360)).toBe(344);
    expect(computeKeyResizeWidth(360, 'ArrowLeft', true, 'right', 280, 960, 360)).toBe(408);
    expect(computeKeyResizeWidth(360, 'ArrowRight', true, 'right', 280, 960, 360)).toBe(312);
    expect(computeKeyResizeWidth(360, 'Home', false, 'right', 280, 960, 360)).toBe(280);
    expect(computeKeyResizeWidth(360, 'End', false, 'right', 280, 960, 360)).toBe(960);
    expect(computeKeyResizeWidth(520, 'Enter', false, 'right', 280, 960, 360)).toBe(360);

    // Unhandled key
    expect(computeKeyResizeWidth(360, 'Tab', false, 'right', 280, 960, 360)).toBeNull();
  });

  test('loadPanelWidth and savePanelWidth persist and guard against invalid values', () => {
    const store = new Map<string, string>();
    const prevStorage = globalThis.localStorage;

    Object.defineProperty(globalThis, 'localStorage', {
      configurable: true,
      value: {
        getItem: (k: string) => store.get(k) ?? null,
        setItem: (k: string, v: string) => {
          store.set(k, v);
        }
      }
    });

    try {
      expect(loadPanelWidth('test.w', 248, 180, 480)).toBe(248);

      savePanelWidth('test.w', 312.4);
      expect(store.get('test.w')).toBe('312');
      expect(loadPanelWidth('test.w', 248, 180, 480)).toBe(312);

      store.set('test.w', '9999');
      expect(loadPanelWidth('test.w', 248, 180, 480)).toBe(480);
      expect(loadPanelWidth('test.w', 248, 180)).toBe(9999);

      store.set('test.w', 'not-a-number');
      expect(loadPanelWidth('test.w', 248, 180, 480)).toBe(248);

      store.set('test.w', '');
      expect(loadPanelWidth('test.w', 248, 180, 480)).toBe(248);
    } finally {
      Object.defineProperty(globalThis, 'localStorage', {
        configurable: true,
        value: prevStorage
      });
    }
  });

  test('computeSplitLayout stacks on the chat width left after a docked drawer', () => {
    expect(computeSplitLayout(1032, 0)).toEqual({ stacked: false, primaryExtra: 0 });
    expect(computeSplitLayout(700, 0)).toEqual({ stacked: true, primaryExtra: 0 });
    // 1032 - 360 = 672 < 720: stack so the drawer's pane keeps a full-width chat column.
    expect(computeSplitLayout(1032, 360)).toEqual({ stacked: true, primaryExtra: 0 });
    expect(computeSplitLayout(1200, 360)).toEqual({ stacked: false, primaryExtra: 360 });
    // Stored widths below the minimum still reserve the minimum drawer width; wide drawers reserve their full width.
    expect(computeSplitLayout(1200, 100)).toEqual({ stacked: false, primaryExtra: 280 });
    expect(computeSplitLayout(2400, 1400)).toEqual({ stacked: false, primaryExtra: 1400 });
    expect(computeSplitLayout(1800, 1400)).toEqual({ stacked: true, primaryExtra: 0 });
  });
});
