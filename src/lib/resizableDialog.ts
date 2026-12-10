// A grip in the lower right corner of a centred dialog. The size is kept per dialog and stays within the window.

const MARGIN = 32;

export function resizableDialog(node: HTMLElement, key: string) {
  const storageKey = `dialogSize.${key}`;
  const grip = document.createElement('div');
  grip.setAttribute('aria-hidden', 'true');
  grip.style.cssText =
    'position:absolute;right:0;bottom:0;width:16px;height:16px;cursor:nwse-resize;touch-action:none;' +
    'background:linear-gradient(135deg,transparent 50%,var(--text-secondary) 50% 58%,transparent 58% 70%,var(--text-secondary) 70% 78%,transparent 78%)';
  node.style.position = 'relative';
  node.appendChild(grip);

  // The CSS limits follow the window, so a size kept from a larger window still fits.
  function apply(width: number, height: number) {
    node.classList.add('sized');
    node.style.width = `${width}px`;
    node.style.height = `${height}px`;
    node.style.maxHeight = `calc(100vh - ${MARGIN}px)`;
    node.style.maxWidth = `calc(100vw - ${MARGIN}px)`;
  }

  try {
    const [width, height] = JSON.parse(localStorage.getItem(storageKey) ?? 'null') ?? [];
    if (width > 0 && height > 0) apply(width, height);
  } catch {
    // An unreadable size leaves the default one.
  }

  grip.addEventListener('pointerdown', (down) => {
    if (down.button !== 0) return;
    down.preventDefault();
    grip.setPointerCapture(down.pointerId);
    const { offsetWidth: startWidth, offsetHeight: startHeight } = node;
    const minWidth = Math.min(320, startWidth);
    const minHeight = Math.min(240, startHeight);
    const clamp = (v: number, min: number, max: number) => Math.round(Math.max(min, Math.min(v, max)));
    const move = (e: PointerEvent) => {
      // The dialog is centred, so it grows on both sides: twice the distance keeps the corner under the pointer.
      apply(
        clamp(startWidth + 2 * (e.clientX - down.clientX), minWidth, window.innerWidth - MARGIN),
        clamp(startHeight + 2 * (e.clientY - down.clientY), minHeight, window.innerHeight - MARGIN),
      );
    };
    const end = () => {
      grip.removeEventListener('pointermove', move);
      if (node.classList.contains('sized')) {
        try {
          localStorage.setItem(storageKey, JSON.stringify([node.offsetWidth, node.offsetHeight]));
        } catch {
          // Not kept; the size still holds while the dialog is open.
        }
      }
    };
    grip.addEventListener('pointermove', move);
    grip.addEventListener('lostpointercapture', end, { once: true });
  });

  return { destroy: () => grip.remove() };
}
