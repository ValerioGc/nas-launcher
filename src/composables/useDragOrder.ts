import { onBeforeUnmount, ref } from 'vue';

const DRAG_THRESHOLD = 6;

/**
 * Moves the elements of a list by dragging them, or one step at a time. Each element carries its
 * id in `data-drag-id`, and `reorder` receives the new order.
 */
export function useDragOrder(ids: () => string[], reorder: (order: string[]) => void) {
  const dragged = ref<string | null>(null);
  const target = ref<string | null>(null);
  let pressed: { id: string; x: number; y: number; element: Element | null } | null = null;
  let justDragged = false;

  function move(id: string, to: string) {
    const order = ids();
    const from = order.indexOf(id);
    const index = order.indexOf(to);
    if (from === -1 || index === -1 || from === index) {
      return;
    }
    order.splice(index, 0, ...order.splice(from, 1));
    reorder(order);
  }

  function step(id: string, by: number) {
    const order = ids();
    const to = order[order.indexOf(id) + by];
    if (to) {
      move(id, to);
    }
  }

  function drag(event: PointerEvent) {
    if (!pressed) {
      return;
    }
    const distance = Math.hypot(event.clientX - pressed.x, event.clientY - pressed.y);
    if (!dragged.value) {
      if (distance < DRAG_THRESHOLD) {
        return;
      }
      // The pointer keeps answering here even while it passes over the page of an application.
      pressed.element?.setPointerCapture(event.pointerId);
    }
    dragged.value = pressed.id;
    const over = document
      .elementFromPoint(event.clientX, event.clientY)
      ?.closest<HTMLElement>('[data-drag-id]')?.dataset.dragId;
    target.value = over && ids().includes(over) ? over : null;
  }

  function stop() {
    globalThis.removeEventListener('pointermove', drag);
    globalThis.removeEventListener('pointerup', drop);
    globalThis.removeEventListener('pointercancel', stop);
    pressed = null;
    dragged.value = null;
    target.value = null;
  }

  function drop() {
    justDragged = Boolean(dragged.value);
    if (dragged.value && target.value) {
      move(dragged.value, target.value);
    }
    stop();
  }

  function press(id: string, event: PointerEvent) {
    if (event.button !== 0) {
      return;
    }
    justDragged = false;
    const element = event.target instanceof Element ? event.target : null;
    pressed = { id, x: event.clientX, y: event.clientY, element };
    globalThis.addEventListener('pointermove', drag);
    globalThis.addEventListener('pointerup', drop);
    globalThis.addEventListener('pointercancel', stop);
  }

  /** True once after a drag, for the click that ends it. */
  function endsDrag() {
    const ended = justDragged;
    justDragged = false;
    return ended;
  }

  onBeforeUnmount(stop);

  return { dragged, target, press, step, endsDrag };
}
