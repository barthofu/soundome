export type ContextMenuAction = {
  type?: 'item';
  label: string;
  icon?: string;
  onSelect: () => unknown;
  pressed?: boolean;
  danger?: boolean;
  disabled?: boolean;
};

export type ContextMenuSeparator = {
  type: 'separator';
};

export type ContextMenuItem = ContextMenuAction | ContextMenuSeparator;

export interface ContextMenuState {
  x: number;
  y: number;
  title?: string;
  items: ContextMenuItem[];
}

function createContextMenuStore() {
  let current: ContextMenuState | null = $state(null);

  function open(
    e: MouseEvent,
    options: { title?: string; items: ContextMenuItem[] },
  ) {
    const target = e.target as HTMLElement | null;
    if (target?.closest('input, textarea, select, [contenteditable="true"]')) {
      return;
    }
    if (options.items.length === 0) return;

    e.preventDefault();
    e.stopPropagation();

    current = {
      x: e.clientX,
      y: e.clientY,
      title: options.title,
      items: options.items,
    };
  }

  function close() {
    current = null;
  }

  return {
    get current() {
      return current;
    },
    open,
    close,
  };
}

export const contextMenu = createContextMenuStore();

export function openContextMenu(
  e: MouseEvent,
  options: { title?: string; items: ContextMenuItem[] },
) {
  contextMenu.open(e, options);
}
