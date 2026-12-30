import Link from "next/link";
import { mateIsOut } from "@/lib/docs";
import { versionRows } from "@/lib/versions";

/** WEB-027: the tested versions, for TUMR and, from its first release on, for TUMR Mate. */
export function Versions() {
  const { rows } = versionRows();
  return (
    <div id="versions" className="mt-12 grid scroll-mt-24 gap-x-10 gap-y-6 border-t border-line pt-8 lg:grid-cols-12" data-reveal>
      <div className="min-w-0 lg:col-span-4">
        <h3 className="t-sub">Tested versions</h3>
        <p className="t-body mt-3 text-ink-2">
          Your project decides: TUMR reads its versions and installs the Android tools that match. Other versions run with the same steps.
        </p>
        <p className="t-desc mt-4">
          <Link className="link" href="/docs/guides/versions/">All tested versions</Link>
        </p>
      </div>
      <div className="table-wrap min-w-0 lg:col-span-8">
        <table className="w-full border-collapse text-left text-[0.95rem] leading-relaxed">
          <thead>
            <tr className="border-b border-line-strong text-ink-2">
              <th scope="col" className="py-3 pr-4 font-medium">Framework</th>
              <th scope="col" className="py-3 pr-4 font-medium">{mateIsOut ? "TUMR, as its own app" : "Tested with TUMR"}</th>
              {mateIsOut && <th scope="col" className="py-3 font-medium">Opens in TUMR Mate</th>}
            </tr>
          </thead>
          <tbody>
            {rows.map((r) => (
              <tr key={r.name} className="border-b border-line align-top">
                <th scope="row" className="py-3 pr-4 font-medium text-ink">{r.name}</th>
                <td className="py-3 pr-4 text-ink">{r.tumr}</td>
                {mateIsOut && (
                  <td className="py-3 text-ink">
                    {r.mate}
                    {r.built && <span className="block text-ink-2">{r.built} with a Mate built on your PC</span>}
                  </td>
                )}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
    </div>
  );
}
