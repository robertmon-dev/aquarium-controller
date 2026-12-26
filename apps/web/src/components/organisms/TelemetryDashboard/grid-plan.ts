export interface GridPlan {
  pinCo2: boolean;
  stretch: { index: number; span: number } | null;
}

interface Item {
  width: number;
  height: number;
  pinned: boolean;
  small: number | null;
}

interface Layout {
  holes: number;
  stretch: GridPlan["stretch"];
}

function layout(columns: number, items: Item[]): Layout {
  const grid: (Item | null)[][] = [];
  const row = (index: number) => {
    while (grid.length <= index) grid.push(Array<Item | null>(columns).fill(null));
    return grid[index] as (Item | null)[];
  };
  const fits = (item: Item, top: number, left: number) => {
    for (let r = top; r < top + item.height; r += 1) {
      for (let c = left; c < left + item.width; c += 1) {
        if (row(r)[c] !== null) return false;
      }
    }
    return true;
  };

  for (const item of items) {
    const lastColumn = item.pinned ? 0 : columns - item.width;
    let placed = false;
    for (let top = 0; !placed; top += 1) {
      for (let left = 0; left <= lastColumn && !placed; left += 1) {
        if (!fits(item, top, left)) continue;
        for (let r = top; r < top + item.height; r += 1) {
          for (let c = left; c < left + item.width; c += 1) row(r)[c] = item;
        }
        placed = true;
      }
    }
  }

  let holes = grid.reduce((sum, cells) => sum + cells.filter((cell) => cell === null).length, 0);
  const last = grid[grid.length - 1] ?? [];
  let rightmost = last.length - 1;
  while (rightmost >= 0 && last[rightmost] === null) rightmost -= 1;
  const trailing = columns - 1 - rightmost;
  const owner = rightmost >= 0 ? last[rightmost] : null;
  let stretch: GridPlan["stretch"] = null;
  if (trailing > 0 && owner && owner.small !== null) {
    stretch = { index: owner.small, span: trailing + 1 };
    holes -= trailing;
  }
  return { holes, stretch };
}

export function planDashboardGrid({
  columns,
  smallCount,
  hasCo2,
}: {
  columns: number;
  smallCount: number;
  hasCo2: boolean;
}): GridPlan {
  const width = Math.max(1, columns);
  const lead = { width: Math.min(2, width), height: 2, small: null };
  const smalls: Item[] = Array.from({ length: smallCount }, (_, index) => ({
    width: 1,
    height: 1,
    pinned: false,
    small: index,
  }));
  const candidates = hasCo2 && width >= 3 ? [true, false] : [false];

  let best: (GridPlan & { holes: number }) | null = null;
  for (const pinCo2 of candidates) {
    const items: Item[] = [{ ...lead, pinned: false }];
    if (hasCo2) items.push({ ...lead, pinned: pinCo2 });
    const result = layout(width, [...items, ...smalls]);
    if (best === null || result.holes < best.holes) {
      best = { pinCo2, stretch: result.stretch, holes: result.holes };
    }
  }
  return { pinCo2: best?.pinCo2 ?? false, stretch: best?.stretch ?? null };
}
