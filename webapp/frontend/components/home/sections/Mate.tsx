import { MateFilm } from "@/components/home/mate/MateFilm";
import { mateIsOut } from "@/lib/docs";

/** TUMR Mate on the home page, from its first release on (`mateIsOut`, MATE-135). */
export function Mate() {
  if (!mateIsOut) return null;
  return (
    <section id="tumr-mate" aria-labelledby="mate-title" className="band mate-band">
      <MateFilm />
    </section>
  );
}
