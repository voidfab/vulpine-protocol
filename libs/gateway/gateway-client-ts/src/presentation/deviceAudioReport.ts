/**
 * A skin's word on the audio device it is on, carried to the gateway as the
 * `device_audio_report` client control so the gateway keeps a device profile per device and path.
 * Behind the hello feature of the same name: the skin declares it
 * (`deviceAudioReport: true` on the client) and the frame goes only to a gateway whose hello offered it. The words
 * are closed and the install id opaque: never a device's label, serial, model or host name. The Glyph's shell (Rust)
 * decides them; the Client Core only carries them.
 */
import type { ClientControl, DeviceAudioReport } from '@voidfab/vulpine-protocol';
import { isPlainObject, ownProp } from '#textBoundary';

/** The hello feature both sides name. */
export const DEVICE_AUDIO_REPORT_FEATURE = 'device_audio_report';

/** The frame's closed class words (protocol `DeviceClass`). */
export const DEVICE_CLASSES = ['desktop', 'laptop', 'phone', 'satellite', 'puck', 'other'] as const;
/** The frame's closed path words (protocol `DeviceAudioPath`). */
export const DEVICE_AUDIO_PATHS = ['builtin', 'wired', 'bluetooth', 'external', 'other'] as const;

/** An install id: 8 to 32 of `a-z 0-9 -`, not starting with `-` (the gateway drops any other). */
const INSTALL_ID = /^[a-z0-9][a-z0-9-]{7,31}$/;

const known = <T extends string>(words: readonly T[], value: unknown): value is T =>
  words.some((word) => word === value);

/** The `device_audio_report` control for `report`, or null when it is outside the gateway's bounds (a word it does
 * not know, an install id that is not the id's shape). */
export function deviceAudioReportControl(report: DeviceAudioReport | null | undefined): ClientControl | null {
  if (!isPlainObject(report)) return null;
  const deviceClass = ownProp(report, 'class');
  const rawPath = ownProp(report, 'path');
  const path = rawPath ?? 'builtin';
  const voiceProcessing = ownProp(report, 'voice_processing');
  const install = ownProp(report, 'install');
  if (!known(DEVICE_CLASSES, deviceClass) || !known(DEVICE_AUDIO_PATHS, path)) return null;
  if (voiceProcessing != null && typeof voiceProcessing !== 'boolean') return null;
  if (install != null && !(typeof install === 'string' && INSTALL_ID.test(install))) return null;
  return {
    type: 'device_audio_report',
    class: deviceClass,
    path,
    ...(voiceProcessing != null ? { voice_processing: voiceProcessing } : {}),
    ...(install != null ? { install } : {}),
  };
}
