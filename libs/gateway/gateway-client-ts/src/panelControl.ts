/**
 * The brain shows, hides or closes the conversation panel. The gateway's `panel_control
 * {panel, op}` goes to the one session whose turn asked, and only to a skin whose hello declared `panel_control`
 * (the Glyph moves its conversation window, Vigil its transcript drawer). Two closed words and no text. What a
 * skin does with it is its own.
 */

/** The hello feature a skin declares to be told (`panelControl: true`). */
export const PANEL_CONTROL_FEATURE = 'panel_control';

export type PanelControlPanel = 'conversation';
export type PanelControlOp = 'show' | 'hide' | 'close';

/** The event the client emits. */
export type PanelControlEvent = {
  type: 'panel_control';
  panel: PanelControlPanel;
  op: PanelControlOp;
};

/** The wire event as the client emits it; null when it is not the closed shape. */
export function panelControlEvent(event: unknown): PanelControlEvent | null {
  if (!event || typeof event !== 'object' || Array.isArray(event)) return null;
  const own = (key: string): unknown => (Object.hasOwn(event, key) ? Reflect.get(event, key) : undefined);
  if (own('type') !== PANEL_CONTROL_FEATURE) return null;
  const panel = own('panel');
  const op = own('op');
  if (panel !== 'conversation') return null;
  if (op !== 'show' && op !== 'hide' && op !== 'close') return null;
  return { type: 'panel_control', panel, op };
}
