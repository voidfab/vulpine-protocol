/**
 * The skin's motion-plan switch. Since the gateway asks the decision
 * model's `motion_plan` question after every finished reply (a face or a gesture for the rig the session drives, the
 * lexicon when the model abstains); the skin's labeled switch turns that off for its session, and on again. Carried
 * as the `motion_plan_switch` client control behind the hello feature of the same name: the skin declares it
 * (`motionPlanSwitch: true` on the client) and sends the frame only to a gateway whose hello offered it. The gateway
 * keeps its config as the ceiling: a station whose `[decision_shadow] motion_plan` is false stays off whatever the
 * switch says, and the Admin's avatar card names which of the two turned it off.
 */
import type { ClientControl } from '@voidfab/vulpine-protocol';

/** The hello feature both sides name. */
export const MOTION_PLAN_SWITCH_FEATURE = 'motion_plan_switch';

/** The frame for the switch's position. */
export function motionPlanSwitchControl(on: boolean): Extract<ClientControl, { type: 'motion_plan_switch' }> {
  return { type: 'motion_plan_switch', on };
}
