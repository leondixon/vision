import { afterEach, beforeEach, describe, expect, test } from 'bun:test';
import {
  isTargetInsideAny,
  listenOutsideClick,
  type ContainableElement,
  type OutsideClickTarget
} from '../src/lib/outsideClick';

class FakeNode {
  isConnected = true;
  private children = new Set<FakeNode>();

  append(child: FakeNode) {
    this.children.add(child);
    return child;
  }

  contains(node: Node | null): boolean {
    if (!node) return false;
    if ((node as unknown as FakeNode) === this) return true;
    for (const child of this.children) {
      if (child.contains(node)) return true;
    }
    return false;
  }
}

class FakeEventTarget implements OutsideClickTarget {
  listeners: Array<{ type: string; listener: EventListener; capture: boolean }> = [];

  addEventListener(
    type: string,
    listener: EventListener,
    options?: boolean | AddEventListenerOptions
  ) {
    const capture = typeof options === 'boolean' ? options : Boolean(options?.capture);
    this.listeners.push({ type, listener, capture });
  }

  removeEventListener(
    type: string,
    listener: EventListener,
    options?: boolean | AddEventListenerOptions
  ) {
    const capture = typeof options === 'boolean' ? options : Boolean(options?.capture);
    this.listeners = this.listeners.filter(
      (entry) => !(entry.type === type && entry.listener === listener && entry.capture === capture)
    );
  }

  dispatch(type: string, target: unknown) {
    const event = { target } as unknown as Event;
    for (const entry of [...this.listeners]) {
      if (entry.type === type) {
        entry.listener(event);
      }
    }
  }
}

const originalNode = (globalThis as { Node?: unknown }).Node;

beforeEach(() => {
  Object.defineProperty(globalThis, 'Node', {
    configurable: true,
    value: FakeNode
  });
});

afterEach(() => {
  if (originalNode === undefined) {
    delete (globalThis as { Node?: unknown }).Node;
  } else {
    Object.defineProperty(globalThis, 'Node', {
      configurable: true,
      value: originalNode
    });
  }
});

describe('isTargetInsideAny', () => {
  test('returns true when target is inside any provided container', () => {
    const popover = new FakeNode();
    const child = popover.append(new FakeNode());
    const trigger = new FakeNode();
    const outside = new FakeNode();

    const containers: Array<ContainableElement | null> = [popover, trigger, null];

    expect(isTargetInsideAny(popover as unknown as EventTarget, containers)).toBe(true);
    expect(isTargetInsideAny(child as unknown as EventTarget, containers)).toBe(true);
    expect(isTargetInsideAny(trigger as unknown as EventTarget, containers)).toBe(true);
    expect(isTargetInsideAny(outside as unknown as EventTarget, containers)).toBe(false);
    expect(isTargetInsideAny(null, containers)).toBe(false);
  });
});

describe('listenOutsideClick', () => {
  test('attaches capture-phase pointerdown and click listeners and fires on outside target', () => {
    const targetBus = new FakeEventTarget();
    const popover = new FakeNode();
    const trigger = new FakeNode();
    const outside = new FakeNode();

    let closedCount = 0;
    const stop = listenOutsideClick(
      () => [popover, trigger],
      () => {
        closedCount += 1;
      },
      targetBus
    );

    expect(targetBus.listeners.length).toBe(2);
    expect(targetBus.listeners.every((l) => l.capture)).toBe(true);

    // Clicking inside popover or trigger should NOT dismiss
    targetBus.dispatch('pointerdown', popover);
    targetBus.dispatch('click', trigger);
    expect(closedCount).toBe(0);

    // Clicking outside should dismiss on pointerdown and click
    targetBus.dispatch('pointerdown', outside);
    expect(closedCount).toBe(1);

    targetBus.dispatch('click', outside);
    expect(closedCount).toBe(2);

    // Detached nodes are ignored
    const detached = new FakeNode();
    detached.isConnected = false;
    targetBus.dispatch('pointerdown', detached);
    expect(closedCount).toBe(2);

    stop();
    expect(targetBus.listeners.length).toBe(0);
  });
});
