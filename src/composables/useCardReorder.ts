import { ref, computed, watch, nextTick, type Ref } from "vue";
import { useDraggable, type DraggableEvent } from "vue-draggable-plus";

/** Class on each card's root element; each card also carries `data-id` with its item's id. */
const CARD_SELECTOR = ".app-edit-card";
/** The grip inside a card that starts a drag. */
const HANDLE_SELECTOR = ".drag-handle";

/**
 * Drag-to-reorder for a vertical list of cards, plus Ctrl/Shift+click multi-select
 * so several cards can be dragged as one group.
 *
 * Bind `listRef` to the list element, give each card `data-id` and
 * `@click="onCardClick($event, item)"`.
 */
export function useCardReorder<T extends { id: string }>(items: Ref<T[]>) {
  // ---- multi-select: Ctrl+click toggles a card, Shift+click selects a range ----
  const selectedIds = ref(new Set<string>());
  // card the last Ctrl/Shift+click landed on, where a Shift+click range starts
  let selectionAnchor: string | null = null;

  const selectedCount = computed(
    () => items.value.filter((item) => selectedIds.value.has(item.id)).length,
  );

  function clearSelection() {
    selectedIds.value = new Set();
    selectionAnchor = null;
  }

  function onCardClick(e: MouseEvent, item: T) {
    if (!e.ctrlKey && !e.shiftKey) return;
    // leave modifier-clicks inside form controls alone (Shift+click in a text field, etc.)
    if ((e.target as HTMLElement).closest("input, button, label")) return;
    e.preventDefault();

    const next = new Set(selectedIds.value);
    if (e.shiftKey && selectionAnchor) {
      const ids = items.value.map((i) => i.id);
      const from = ids.indexOf(selectionAnchor);
      const to = ids.indexOf(item.id);
      if (from !== -1 && to !== -1) {
        const [lo, hi] = from < to ? [from, to] : [to, from];
        ids.slice(lo, hi + 1).forEach((id) => next.add(id));
      }
    } else if (next.has(item.id)) {
      next.delete(item.id);
    } else {
      next.add(item.id);
    }
    selectionAnchor = item.id;
    selectedIds.value = next;
  }

  // ---- drag reordering (vue-draggable-plus, pointer-based) ----
  const listRef = ref<HTMLElement | null>(null);
  const draggingId = ref<string | null>(null);
  // true while a selected card is dragged with other selected cards along with it
  const isGroupDrag = computed(
    () =>
      draggingId.value !== null &&
      selectedIds.value.has(draggingId.value) &&
      selectedCount.value > 1,
  );

  let dragStartPoint: { x: number; y: number } | null = null;

  // Sortable attaches the triggering pointer event at runtime, but its typings leave it out
  function pointOf(e: DraggableEvent<T>) {
    const p = (e as { originalEvent?: PointerEvent }).originalEvent;
    return p && typeof p.clientX === "number"
      ? { x: p.clientX, y: p.clientY }
      : null;
  }

  // a press-and-release on the handle can still fire start/end; only a real drag should regroup
  function pointerTravelled(e: DraggableEvent<T>): boolean {
    const end = pointOf(e);
    if (!dragStartPoint || !end) return true;
    return Math.hypot(end.x - dragStartPoint.x, end.y - dragStartPoint.y) > 4;
  }

  const sortable = useDraggable<T>(listRef, {
    immediate: false,
    handle: HANDLE_SELECTOR,
    draggable: CARD_SELECTOR,
    // pointer events instead of HTML5 drag, which Tauri's file-drop handling swallows on Windows
    forceFallback: true,
    animation: 250,
    ghostClass: "drag-placeholder",
    fallbackClass: "drag-floating",
    onStart: (e: DraggableEvent<T>) => {
      draggingId.value = e.item.dataset.id ?? null;
      dragStartPoint = pointOf(e);
    },
    onEnd: onDragEnd,
  });

  // the list may only exist while it is shown (v-if), so attach Sortable when it appears
  watch(
    listRef,
    (el) => {
      if (el) sortable.start(el);
      else sortable.destroy();
    },
    { flush: "post" },
  );

  function cards(): HTMLElement[] {
    return Array.from(
      listRef.value?.querySelectorAll<HTMLElement>(CARD_SELECTOR) ?? [],
    );
  }

  // slide each card from where it was on screen to where Vue just put it (FLIP)
  function animateFrom(before: Map<string, DOMRect>) {
    for (const el of cards()) {
      const prev = before.get(el.dataset.id!);
      if (!prev) continue;
      const now = el.getBoundingClientRect();
      const dx = prev.left - now.left;
      const dy = prev.top - now.top;
      if (!dx && !dy) continue;
      el.style.transition = "none";
      el.style.transform = `translate(${dx}px, ${dy}px)`;
      el.getBoundingClientRect(); // commit the start position before animating
      el.style.transition = "transform 0.25s ease";
      el.style.transform = "";
      el.addEventListener("transitionend", () => (el.style.transition = ""), {
        once: true,
      });
    }
  }

  async function onDragEnd(e: DraggableEvent<T>) {
    const draggedId = draggingId.value;
    const group = isGroupDrag.value && pointerTravelled(e);
    draggingId.value = null;
    dragStartPoint = null;
    const oldIndex = e.oldDraggableIndex;
    const newIndex = e.newDraggableIndex;
    if (!draggedId || oldIndex === undefined || newIndex === undefined) return;
    if (oldIndex === newIndex && !group) return;

    const before = new Map(
      cards().map((el) => [el.dataset.id!, el.getBoundingClientRect()]),
    );

    // Sortable moved the element itself; put it back so Vue stays the one that owns DOM order
    if (oldIndex !== newIndex) {
      e.item.remove();
      e.from.insertBefore(e.item, cards()[oldIndex] ?? null);
    }

    // order with only the dragged card moved, as Sortable showed it
    const order = [...items.value];
    const [dragged] = order.splice(oldIndex, 1);
    order.splice(newIndex, 0, dragged);

    if (group) {
      // gather the other selected cards around the dragged one, keeping their relative order
      const isSelected = (item: T) => selectedIds.value.has(item.id);
      const block = items.value.filter(isSelected);
      const rest = order.filter((item) => item.id === draggedId || !isSelected(item));
      rest.splice(rest.indexOf(dragged), 1, ...block);
      items.value = rest;
    } else {
      items.value = order;
    }

    await nextTick();
    animateFrom(before);
  }

  return {
    listRef,
    selectedIds,
    selectedCount,
    clearSelection,
    onCardClick,
    draggingId,
    isGroupDrag,
  };
}
