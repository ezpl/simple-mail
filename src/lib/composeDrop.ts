/** Whether a drop at this physical-pixel position landed inside an element matching `selector`. */
function isOver(position: { x: number; y: number }, selector: string): boolean {
  const ratio = window.devicePixelRatio || 1;
  return !!document.elementFromPoint(position.x / ratio, position.y / ratio)?.closest(selector);
}

/** Whether a drop at this physical-pixel position landed on the open compose pane. */
export function isOverCompose(position: { x: number; y: number }): boolean {
  return isOver(position, '.compose-pane');
}

/** Whether a drop at this physical-pixel position landed on the chat view, whose files go to its reply box. */
export function isOverChatReply(position: { x: number; y: number }): boolean {
  return isOver(position, '.chat-drop-zone');
}
