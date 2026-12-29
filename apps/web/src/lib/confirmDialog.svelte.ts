export interface ConfirmOptions {
  title?: string;
  message: string;
  confirmLabel?: string;
  cancelLabel?: string;
  danger?: boolean;
}

interface PendingDialog {
  mode: 'confirm' | 'alert';
  title: string;
  message: string;
  confirmLabel: string;
  cancelLabel: string;
  danger: boolean;
  resolve: (value: boolean) => void;
}

function createConfirmDialogStore() {
  let queue: PendingDialog[] = $state([]);

  let current = $derived(queue[0] ?? null);

  function enqueue(item: PendingDialog) {
    queue = [...queue, item];
  }

  function settle(result: boolean) {
    const active = queue[0];
    if (!active) return;
    queue = queue.slice(1);
    active.resolve(result);
  }

  function confirm(options: ConfirmOptions | string): Promise<boolean> {
    const opts: ConfirmOptions = typeof options === 'string' ? { message: options } : options;
    return new Promise((resolve) => {
      enqueue({
        mode: 'confirm',
        title: opts.title ?? 'Confirm',
        message: opts.message,
        confirmLabel: opts.confirmLabel ?? (opts.danger ? 'Delete' : 'Confirm'),
        cancelLabel: opts.cancelLabel ?? 'Cancel',
        danger: opts.danger ?? false,
        resolve,
      });
    });
  }

  function alert(message: string, title = 'Error'): Promise<void> {
    return new Promise((resolve) => {
      enqueue({
        mode: 'alert',
        title,
        message,
        confirmLabel: 'OK',
        cancelLabel: '',
        danger: false,
        resolve: () => resolve(),
      });
    });
  }

  return {
    get current() {
      return current;
    },
    confirm,
    alert,
    settle,
  };
}

export const confirmDialog = createConfirmDialogStore();

export function confirmAction(options: ConfirmOptions | string): Promise<boolean> {
  return confirmDialog.confirm(options);
}

export function alertMessage(message: string, title?: string): Promise<void> {
  return confirmDialog.alert(message, title);
}
