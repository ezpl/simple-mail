/** Whether a drop at this physical-pixel position landed on the open compose pane. */
export function isOverCompose(position: { x: number; y: number }): boolean {
  const ratio = window.devicePixelRatio || 1;
  return !!document.elementFromPoint(position.x / ratio, position.y / ratio)?.closest('.compose-pane');
}
