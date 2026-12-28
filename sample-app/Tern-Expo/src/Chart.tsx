import { useEffect, useMemo, useRef, useState } from 'react';
import { PanResponder, StyleSheet, Text, View } from 'react-native';

import { money, thin } from './money';
import { BILL, INK, raised, SOFT, sunk } from './soft';

const POINTS = 56;
const TALL = 190;
const EDGE = 18;

type Props = { values: number[]; days: number; hidden: boolean; onPick: (index: number | null) => void };

/** A fine line in a sunken field. Lay a finger on it: the knob shows the balance of that day. */
export function Chart({ values, days, hidden, onPick }: Props) {
  const [wide, setWide] = useState(0);
  const [picked, setPicked] = useState<number | null>(null);
  const target = useMemo(() => stretch(thin(values, POINTS)), [values]);
  const [line, setLine] = useState(target);
  const from = useRef(target);

  // the line flows from one period into the next
  useEffect(() => {
    const start = from.current;
    const begun = Date.now();
    let frame = 0;
    const step = () => {
      const t = Math.min(1, (Date.now() - begun) / 320);
      const eased = 1 - (1 - t) ** 3;
      from.current = target.map((v, i) => start[i] + (v - start[i]) * eased);
      setLine(from.current);
      if (t < 1) frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [target]);

  const low = Math.min(...values);
  const high = Math.max(...values);
  const x = (i: number) => EDGE + (i * (wide - 2 * EDGE)) / (POINTS - 1);
  const y = (v: number) => EDGE + (1 - v) * (TALL - 2 * EDGE);

  const live = useRef({ wide, days, onPick });
  live.current = { wide, days, onPick };
  const pan = useMemo(() => {
    const at = (px: number) => {
      const { wide: w, days: d, onPick: tell } = live.current;
      const share = Math.max(0, Math.min(1, (px - EDGE) / (w - 2 * EDGE)));
      const index = Math.round(share * d);
      setPicked(index);
      tell(index);
    };
    const end = () => {
      setPicked(null);
      live.current.onPick(null);
    };
    return PanResponder.create({
      onStartShouldSetPanResponder: () => true,
      onPanResponderGrant: e => at(e.nativeEvent.locationX),
      onPanResponderMove: e => at(e.nativeEvent.locationX),
      onPanResponderTerminationRequest: (_, g) => Math.abs(g.dy) > Math.abs(g.dx) * 2,
      onPanResponderRelease: end,
      onPanResponderTerminate: end,
    });
  }, []);

  const share = picked === null ? 1 : picked / days;
  const place = share * (POINTS - 1);
  const a = Math.floor(place);
  const height = line[a] + ((line[Math.min(POINTS - 1, a + 1)] ?? line[a]) - line[a]) * (place - a);
  const knob = { left: x(place), top: y(height) };

  return (
    <View
      style={[styles.field, sunk(1.2)]}
      onLayout={e => setWide(e.nativeEvent.layout.width)}
      accessible
      accessibilityRole="image"
      accessibilityLabel={hidden ? 'Balance chart, amounts hidden' : `Balance chart, from ${money(values[0])} to ${money(values[values.length - 1])}, lowest ${money(low)}, highest ${money(high)}`}
      {...pan.panHandlers}>
      {wide > 0 && (
        <View style={StyleSheet.absoluteFill} pointerEvents="none">
          {[0, 0.5, 1].map(v => (
            <View key={v} style={[styles.rule, { top: y(v), width: wide - 2 * EDGE }]} />
          ))}
          {line.slice(1).map((v, i) => {
            const dx = x(i + 1) - x(i);
            const dy = y(v) - y(line[i]);
            const long = Math.hypot(dx, dy);
            return (
              <View
                key={i}
                style={[
                  styles.piece,
                  {
                    width: long + 1.6,
                    left: (x(i) + x(i + 1)) / 2 - long / 2 - 0.8,
                    top: (y(line[i]) + y(v)) / 2 - 1.25,
                    transform: [{ rotate: `${Math.atan2(dy, dx)}rad` }],
                    backgroundColor: picked !== null && i >= place ? '#A8B1BB' : INK,
                  },
                ]}
              />
            );
          })}
          {picked !== null && <View style={[styles.plumb, { left: knob.left - 0.75 }]} />}
          <View style={[styles.knob, raised(0.4), { left: knob.left - 11, top: knob.top - 11 }]}>
            <View style={styles.dot} />
          </View>
          {!hidden && picked === null && <Text style={[styles.scale, { top: y(1) + 3 }]}>{money(high).slice(0, -3)}</Text>}
          {!hidden && picked === null && <Text style={[styles.scale, { top: y(0) - 19 }]}>{money(low).slice(0, -3)}</Text>}
        </View>
      )}
    </View>
  );
}

/** Between 0 (lowest) and 1 (highest), always with the same number of points. */
function stretch(values: number[]): number[] {
  const low = Math.min(...values);
  const span = Math.max(...values) - low || 1;
  return Array.from({ length: POINTS }, (_, i) => {
    const at = (i * (values.length - 1)) / (POINTS - 1);
    const a = Math.floor(at);
    const b = Math.min(values.length - 1, a + 1);
    return (values[a] + (values[b] - values[a]) * (at - a) - low) / span;
  });
}

const styles = StyleSheet.create({
  field: { height: TALL, borderRadius: 26, overflow: 'hidden' },
  rule: { position: 'absolute', left: EDGE, height: 1, backgroundColor: '#1C283314' },
  piece: { position: 'absolute', height: 2.5, borderRadius: 1.25 },
  plumb: { position: 'absolute', top: 10, bottom: 10, width: 1.5, backgroundColor: BILL, opacity: 0.55 },
  knob: { position: 'absolute', width: 22, height: 22, borderRadius: 11, alignItems: 'center', justifyContent: 'center' },
  dot: { width: 10, height: 10, borderRadius: 5, backgroundColor: BILL },
  scale: { position: 'absolute', left: EDGE, fontSize: 12, color: SOFT, fontVariant: ['tabular-nums'] },
});
