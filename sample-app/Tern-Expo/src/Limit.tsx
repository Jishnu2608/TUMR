import { useMemo, useRef } from 'react';
import { PanResponder, StyleSheet, Text, View } from 'react-native';

import { money } from './money';
import { BILL, INK, raised, SOFT, sunk } from './soft';

const SIZE = 148;
const REACH = 135;
const LOW = 10000;
const HIGH = 60000;
const TICKS = 31;

const angleOf = (limit: number) => -REACH + ((limit - LOW) / (HIGH - LOW)) * 2 * REACH;

type Props = { limit: number; spent: number; hidden: boolean; onLimit: (cents: number) => void };

/** A knob for the weekly limit. The ring around it fills with what is spent already. */
export function Limit({ limit, spent, hidden, onLimit }: Props) {
  const tell = useRef(onLimit);
  tell.current = onLimit;
  const pan = useMemo(() => {
    const at = (x: number, y: number) => {
      const angle = (Math.atan2(x - SIZE / 2, SIZE / 2 - y) * 180) / Math.PI;
      const share = (Math.max(-REACH, Math.min(REACH, angle)) + REACH) / (2 * REACH);
      tell.current(Math.round((LOW + share * (HIGH - LOW)) / 1000) * 1000);
    };
    return PanResponder.create({
      onStartShouldSetPanResponder: () => true,
      onPanResponderTerminationRequest: () => false,
      onPanResponderGrant: e => at(e.nativeEvent.locationX, e.nativeEvent.locationY),
      onPanResponderMove: e => at(e.nativeEvent.locationX, e.nativeEvent.locationY),
    });
  }, []);

  const over = spent > limit;
  const filled = Math.min(1, spent / limit);
  return (
    <View style={[styles.card, raised(1)]}>
      <View
        style={styles.dial}
        accessible
        accessibilityRole="adjustable"
        accessibilityLabel="Weekly limit"
        accessibilityValue={{ text: money(limit) }}
        accessibilityActions={[{ name: 'increment' }, { name: 'decrement' }]}
        onAccessibilityAction={e => onLimit(Math.max(LOW, Math.min(HIGH, limit + (e.nativeEvent.actionName === 'increment' ? 1000 : -1000))))}
        {...pan.panHandlers}>
        <View style={StyleSheet.absoluteFill} pointerEvents="none">
          {Array.from({ length: TICKS }, (_, i) => {
            const share = i / (TICKS - 1);
            return (
              <View key={i} style={[styles.spoke, { transform: [{ rotate: `${-REACH + share * 2 * REACH}deg` }] }]}>
                <View style={[styles.tick, share <= filled && { backgroundColor: over ? BILL : INK, opacity: 1, height: 9 }]} />
              </View>
            );
          })}
          <View style={[styles.well, sunk(0.9)]}>
            <View style={[styles.knob, raised(0.7), { transform: [{ rotate: `${angleOf(limit)}deg` }] }]}>
              <View style={styles.mark} />
            </View>
          </View>
        </View>
      </View>
      <View style={styles.words}>
        <Text style={styles.title}>Weekly limit</Text>
        <Text style={styles.limit}>{hidden ? '•••' : money(limit).slice(0, -3)}</Text>
        <Text style={[styles.left, over && { color: BILL, fontWeight: '600' }]}>
          {hidden ? 'Turn the knob to set it' : over ? `${money(spent - limit)} over` : `${money(limit - spent)} left`}
        </Text>
      </View>
    </View>
  );
}

const styles = StyleSheet.create({
  card: { flexDirection: 'row', alignItems: 'center', gap: 20, borderRadius: 30, padding: 18 },
  dial: { width: SIZE, height: SIZE },
  spoke: { position: 'absolute', left: SIZE / 2 - 1.25, top: 0, width: 2.5, height: SIZE },
  tick: { width: 2.5, height: 6, borderRadius: 1.25, backgroundColor: SOFT, opacity: 0.35 },
  well: { position: 'absolute', left: 17, top: 17, width: SIZE - 34, height: SIZE - 34, borderRadius: SIZE, alignItems: 'center', justifyContent: 'center' },
  knob: { width: 86, height: 86, borderRadius: 43, alignItems: 'center' },
  mark: { width: 5, height: 17, borderRadius: 2.5, marginTop: 8, backgroundColor: BILL },
  words: { flex: 1, gap: 2 },
  title: { fontSize: 15, color: SOFT },
  limit: { fontSize: 32, fontWeight: '300', color: INK, fontVariant: ['tabular-nums'] },
  left: { fontSize: 15, color: SOFT, fontVariant: ['tabular-nums'] },
});
