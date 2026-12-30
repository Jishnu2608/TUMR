// MATE-172: Settings, "TUMR Mate": the devices that have it, and the way to take it off again.
import { useCallback, useEffect, useState } from "react";
import { call } from "./api";
import { here, useMyDevices } from "./Devices";
import { useDevices } from "./MateStart";

interface Row { key: string; name: string; id: string | null; cable: boolean }

export function MateRemove() {
  const { devices: mine, change } = useMyDevices();
  const seen = useDevices();
  // not paired: only its Mate itself can say that it is there
  const others = seen.filter((d) => d.kind !== "network" && !d.pair && !mine.some((m) => m.pair && m.id === d.id));
  const ask = others.map((d) => d.id).join(" ");
  const [has, setHas] = useState<string[]>([]);
  const look = useCallback(() => {
    const ids = ask.split(" ").filter(Boolean);
    Promise.all(ids.map((target) => call<{ mates: { package: string }[] }>("mate.status", { target }).then((v) => (v.mates.some((m) => m.package === "com.tumr.mate") ? target : ""), () => "")))
      .then((l) => setHas(l.filter(Boolean)));
  }, [ask]);
  useEffect(look, [look]);
  const [sure, setSure] = useState("");
  const [busy, setBusy] = useState("");
  const [said, setSaid] = useState("");
  const rows: Row[] = [
    ...mine.filter((m) => m.pair).map((m) => {
      const cable = seen.find((d) => d.kind === "usb" && d.pair === m.pair);
      return { key: m.pair, name: m.name, id: cable?.id ?? (here(m) ? m.id : null), cable: !!cable || (!m.wifi && m.cable) };
    }),
    ...others.filter((d) => has.includes(d.id)).map((d) => ({ key: d.id, name: d.kind === "emulator" ? "The emulator" : d.name ?? d.model ?? "Your phone", id: d.id, cable: true })),
  ];
  if (rows.length === 0) return null;
  const remove = async (r: Row) => {
    setBusy(r.key);
    setSaid("");
    try {
      const v = await call<{ asked: boolean }>("mate.remove", { target: r.id, package: "com.tumr.mate", confirm: true });
      setSaid(v.asked ? `${r.name} asks you now: confirm it there.` : `TUMR Mate is off ${r.name}.`);
      await change({});
      look();
    } catch (e) {
      setSaid(String(e));
    }
    setBusy("");
    setSure("");
  };
  return (
    <section className="mate-remove">
      <h3>TUMR Mate on your devices</h3>
      <ul>
        {rows.map((r) => (
          <li key={r.key}>
            <span><b>{r.name}</b>{!r.id && <small>Not here. Open TUMR Mate on it, or uninstall it there like any app.</small>}</span>
            {sure === r.key ? (
              <span className="sure" role="alertdialog" aria-label={`Uninstall TUMR Mate from ${r.name}?`}>
                <span>What your projects saved in it goes for good. Your projects on this PC stay.</span>
                <button className="secondary danger" disabled={!!busy} onClick={() => remove(r)}>{busy ? "Uninstalling…" : "Uninstall"}</button>
                <button className="link" autoFocus disabled={!!busy} onClick={() => setSure("")}>Keep it</button>
              </span>
            ) : (
              r.id && <button className="secondary" disabled={!!busy} onClick={() => { setSaid(""); setSure(r.key); }} aria-label={`Uninstall TUMR Mate from ${r.name}`}>Uninstall…</button>
            )}
          </li>
        ))}
      </ul>
      <p className="small" role="status">{said}</p>
    </section>
  );
}
