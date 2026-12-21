/**
 * A chip the operator can tap. A gateway chip that carries an `action` is a button on the skin;
 * the tap goes back as the `chip_tap` client control, naming the chip by its id and the action it declared, behind
 * the hello feature of the same name: the skin declares it (`chipTap: true` on the client), and the gateway stamps an
 * action only on a chip for a client that declared it and reads the frame only from one. The skin never holds what
 * the action works on: `run_as_turn` (the `missed_address_offer` chip) runs the words the gateway kept, which never
 * cross the wire, at most once while the chip lives.
 */
import type { ChipAction, ClientControl } from '@voidfab/vulpine-protocol';

/** The hello feature both sides name. */
export const CHIP_TAP_FEATURE = 'chip_tap';

/** The frame for one tap on chip `id`, whose `chip` event declared `action`. */
export function chipTapControl(id: number, action: ChipAction): Extract<ClientControl, { type: 'chip_tap' }> {
  return { type: 'chip_tap', id, action };
}

/** The skin's own words for the tap's button, by action (the chip's `text_key` still says what it is). */
export function chipActionLabel(action: ChipAction): string {
  switch (action) {
    case 'run_as_turn':
      return 'Run it';
    case 'undo':
      return 'Undo';
    case 'snooze':
      return 'Snooze';
  }
}
