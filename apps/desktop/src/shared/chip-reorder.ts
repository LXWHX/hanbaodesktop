export interface DraggableChipItem {
  id: string;
  label: string;
  color: string;
  selected: boolean;
}

function escapeHtml(raw: string): string {
  return raw
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;")
    .replace(/"/g, "&quot;");
}

export function renderChipGridHtml(items: DraggableChipItem[]): string {
  return `<div class="np-chip-grid">${items
    .map(
      (item) =>
        `<button type="button" class="np-drag-chip${item.selected ? " is-selected" : ""}" data-chip-id="${escapeHtml(item.id)}" style="--chip-color:${escapeHtml(item.color)}"><span class="np-drag-chip-dot" aria-hidden="true"></span><span class="np-drag-chip-label">${escapeHtml(item.label)}</span></button>`
    )
    .join("")}</div>`;
}

export function bindDraggableChipGrid(
  gridEl: HTMLElement,
  opts: {
    getOrder: () => string[];
    onToggle: (id: string) => void;
    onReorder: (nextOrder: string[]) => void;
    disabled?: boolean;
  }
): void {
  const DRAG_THRESHOLD_PX = 4;

  const findChips = () =>
    Array.from(gridEl.querySelectorAll<HTMLButtonElement>(".np-drag-chip[data-chip-id]"));

  gridEl.addEventListener("pointerdown", (downEvt) => {
    if (opts.disabled || downEvt.button !== 0) return;
    const chip = (downEvt.target as HTMLElement | null)?.closest<HTMLButtonElement>(
      ".np-drag-chip[data-chip-id]"
    );
    if (!chip || !gridEl.contains(chip)) return;

    const chipId = chip.dataset.chipId!;
    const initialOrder = [...opts.getOrder()];
    const fromIndex = initialOrder.indexOf(chipId);
    if (fromIndex < 0) return;

    downEvt.preventDefault();

    const startX = downEvt.clientX;
    const startY = downEvt.clientY;
    const chipRect = chip.getBoundingClientRect();
    const offsetX = downEvt.clientX - chipRect.left;
    const offsetY = downEvt.clientY - chipRect.top;

    let dragging = false;
    let cancelled = false;
    let ghost: HTMLElement | null = null;
    let currentOrder = [...initialOrder];

    const cleanup = () => {
      document.removeEventListener("pointermove", onMove);
      document.removeEventListener("pointerup", onUp);
      document.removeEventListener("pointercancel", onCancel);
      document.removeEventListener("keydown", onKey);
      document.body.classList.remove("np-chip-grabbing");
      chip.classList.remove("is-drag-placeholder");
      if (ghost) {
        ghost.remove();
        ghost = null;
      }
    };

    const startDrag = () => {
      dragging = true;
      document.body.classList.add("np-chip-grabbing");
      chip.classList.add("is-drag-placeholder");

      ghost = chip.cloneNode(true) as HTMLElement;
      ghost.classList.remove("is-drag-placeholder");
      ghost.classList.add("np-drag-chip-ghost");
      ghost.style.width = `${chipRect.width}px`;
      ghost.style.height = `${chipRect.height}px`;
      ghost.style.left = `${chipRect.left}px`;
      ghost.style.top = `${chipRect.top}px`;
      document.body.appendChild(ghost);
    };

    const updateTargetSlot = (clientX: number, clientY: number) => {
      const chips = findChips();
      let targetIdx = -1;
      for (let i = 0; i < chips.length; i++) {
        const r = chips[i].getBoundingClientRect();
        if (clientX >= r.left - 3 && clientX <= r.right + 3 && clientY >= r.top - 3 && clientY <= r.bottom + 3) {
          targetIdx = i;
          break;
        }
      }
      if (targetIdx < 0) return;
      const curIdx = currentOrder.indexOf(chipId);
      if (curIdx < 0 || curIdx === targetIdx) return;

      const targetChip = chips[targetIdx];
      if (targetIdx > curIdx) {
        gridEl.insertBefore(chip, targetChip.nextSibling);
      } else {
        gridEl.insertBefore(chip, targetChip);
      }

      currentOrder.splice(curIdx, 1);
      currentOrder.splice(targetIdx, 0, chipId);
    };

    const onMove = (moveEvt: PointerEvent) => {
      if (cancelled) return;
      const dx = moveEvt.clientX - startX;
      const dy = moveEvt.clientY - startY;
      if (!dragging && Math.hypot(dx, dy) >= DRAG_THRESHOLD_PX) {
        startDrag();
      }
      if (!dragging || !ghost) return;

      ghost.style.left = `${moveEvt.clientX - offsetX}px`;
      ghost.style.top = `${moveEvt.clientY - offsetY}px`;
      updateTargetSlot(moveEvt.clientX, moveEvt.clientY);
    };

    const onKey = (keyEvt: KeyboardEvent) => {
      if (keyEvt.key === "Escape" && dragging) {
        cancelled = true;
        // Restore DOM order
        const byId = new Map(findChips().map((el) => [el.dataset.chipId!, el]));
        for (const id of initialOrder) {
          const el = byId.get(id);
          if (el) gridEl.appendChild(el);
        }
        cleanup();
      }
    };

    const onCancel = () => {
      cancelled = true;
      cleanup();
    };

    const onUp = () => {
      const wasDragging = dragging;
      const didCancel = cancelled;
      cleanup();
      if (didCancel) return;
      if (!wasDragging) {
        opts.onToggle(chipId);
        return;
      }
      const changed = currentOrder.some((id, idx) => id !== initialOrder[idx]);
      if (changed) {
        opts.onReorder(currentOrder);
      }
    };

    document.addEventListener("pointermove", onMove);
    document.addEventListener("pointerup", onUp);
    document.addEventListener("pointercancel", onCancel);
    document.addEventListener("keydown", onKey);
  });
}
