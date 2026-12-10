/** How long a message is on screen, in a focused window, before it counts as read. */
export const READ_DELAY_MS = 2000;

export const attended = () => document.visibilityState === 'visible' && document.hasFocus();

/** Runs `fire` after READ_DELAY_MS of unbroken attention. Returns the cancel. */
export function whenSeen(fire: () => void): () => void {
  let since = Date.now();
  const timer = setInterval(() => {
    if (!attended()) since = Date.now();
    else if (Date.now() - since >= READ_DELAY_MS) { clearInterval(timer); fire(); }
  }, 250);
  return () => clearInterval(timer);
}
