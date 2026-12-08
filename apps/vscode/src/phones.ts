// VSC-PHONE-01: the "Run on Phone…" pick. Pure functions over the Core's `device.list` answer, so
// they can be tested without VS Code. Phones are shown by model and opaque id (`d-…`), never by
// serial number.

export interface PhoneItem {
  id: string;
  label: string;
  description: string;
  detail?: string;
  /** `authorised`, `unauthorized`, `offline`, `disconnected` … */
  status: string;
}

/** USB phones from `device.list` (emulators are left out: "Run on Emulator" covers them). */
export function phoneItems(list: any): PhoneItem[] {
  const registry: any[] = Array.isArray(list?.registry) ? list.registry : [];
  return registry
    .filter((d) => d && d.kind !== "emulator" && typeof d.id === "string")
    .map((d) => {
      const status = String(d.status ?? "unknown");
      const model = d.model ? String(d.model) : "Android phone";
      const ready = status === "authorised";
      return {
        id: d.id,
        label: `$(device-mobile) ${model}`,
        description: `${d.id} · ${status}`,
        detail: ready
          ? undefined
          : status === "unauthorized"
            ? 'Accept "Allow USB debugging?" on the phone first'
            : "Not ready: unplug and replug it, or check the connection",
        status,
      };
    })
    .sort((a, b) => Number(b.status === "authorised") - Number(a.status === "authorised"));
}

/** What to tell the user when there is no phone to pick. */
export const NO_PHONE =
  "No phone found. Connect an Android phone (Android 10 or newer) with a data cable, turn on USB debugging (Settings › Developer options) and accept \"Allow USB debugging?\".";
