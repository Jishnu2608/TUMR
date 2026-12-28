import { StatusBar } from 'expo-status-bar';
import { useMemo, useRef, useState } from 'react';
import { Animated, LayoutAnimation, ScrollView, StyleSheet, Text, useWindowDimensions, View } from 'react-native';

import { Chart } from './src/Chart';
import { Limit } from './src/Limit';
import { dayText, history, Kind, kinds, latest, money, Payment, Period, periods, spentThisWeek } from './src/money';
import { BILL, GROUND, INK, Key, raised, SOFT, sunk } from './src/soft';

export default function App() {
  const { width, height } = useWindowDimensions();
  const [period, setPeriod] = useState(periods[1]);
  const [picked, setPicked] = useState<number | null>(null);
  const [hidden, setHidden] = useState(false);
  const [kind, setKind] = useState<Kind | null>(null);
  const [open, setOpen] = useState<number | null>(null);
  const [limit, setLimit] = useState(35000);

  const values = useMemo(() => history(period.days), [period]);
  const now = values[picked ?? values.length - 1];
  const change = now - values[0];
  const shown = latest.filter(p => !kind || p.kind === kind);
  const wide = width > height;

  const smooth = () => LayoutAnimation.configureNext({ duration: 220, create: { type: 'easeInEaseOut', property: 'opacity' }, update: { type: 'easeInEaseOut' }, delete: { type: 'easeInEaseOut', property: 'opacity' } });

  const top = (
    <View style={styles.block}>
      <Text style={styles.brand}>Tern</Text>
      <View>
        <Text style={styles.label}>{picked === null ? 'Balance' : `Balance, ${dayText(period.days - picked)}`}</Text>
        <View style={styles.line}>
          <Text style={styles.balance} numberOfLines={1} adjustsFontSizeToFit>
            {hidden ? '€ ••••••' : money(now)}
          </Text>
          <Key label={hidden ? 'Show amounts' : 'Hide amounts'} selected={hidden} onPress={() => setHidden(!hidden)} style={styles.eye}>
            <Text style={styles.eyeText}>{hidden ? 'Show' : 'Hide'}</Text>
          </Key>
        </View>
        <Text style={styles.change}>
          <Text style={[styles.strong, change < 0 && { color: BILL }]}>{hidden ? '•••' : money(change, true)}</Text>
          {` since ${dayText(period.days)}`}
        </Text>
      </View>
      <Chart values={values} days={period.days} hidden={hidden} onPick={setPicked} />
      <Switch chosen={period} onChoose={setPeriod} />
    </View>
  );
  const rest = (
    <View style={styles.block}>
      <Limit limit={limit} spent={spentThisWeek()} hidden={hidden} onLimit={setLimit} />
      <Text style={styles.heading}>Payments</Text>
      <ScrollView horizontal showsHorizontalScrollIndicator={false} style={styles.bleed} contentContainerStyle={styles.chips}>
        {kinds.map(k => (
          <Key
            key={k}
            label={k}
            selected={k === kind}
            onPress={() => {
              smooth();
              setKind(k === kind ? null : k);
            }}
            style={styles.chip}>
            <Text style={[styles.chipText, k === kind && { color: BILL }]}>{k}</Text>
          </Key>
        ))}
      </ScrollView>
      <View style={[styles.list, raised(1)]}>
        {shown.map((p, i) => (
          <Row
            key={p.id}
            payment={p}
            first={i === 0}
            hidden={hidden}
            open={open === p.id}
            onPress={() => {
              smooth();
              setOpen(open === p.id ? null : p.id);
            }}
          />
        ))}
      </View>
      <Text style={styles.foot}>A sample app: names and amounts are made up.</Text>
    </View>
  );

  return (
    <View style={styles.screen}>
      <StatusBar style="dark" />
      <ScrollView contentContainerStyle={[styles.page, wide && styles.wide]}>
        {wide ? (
          <>
            <View style={styles.half}>{top}</View>
            <View style={styles.half}>{rest}</View>
          </>
        ) : (
          <>
            {top}
            {rest}
          </>
        )}
      </ScrollView>
      <View style={styles.cap} pointerEvents="none" />
    </View>
  );
}

/** One raised piece that slides in a groove. */
function Switch({ chosen, onChoose }: { chosen: Period; onChoose: (p: Period) => void }) {
  const [wide, setWide] = useState(0);
  const place = useRef(new Animated.Value(periods.indexOf(chosen))).current;
  const part = (wide - 10) / periods.length;
  return (
    <View style={[styles.groove, sunk(0.9)]} onLayout={e => setWide(e.nativeEvent.layout.width)} accessibilityRole="tablist">
      {wide > 0 && (
        <Animated.View style={[styles.slider, raised(0.5), { width: part, transform: [{ translateX: place.interpolate({ inputRange: [0, periods.length - 1], outputRange: [0, part * (periods.length - 1)] }) }] }]} />
      )}
      {periods.map((p, i) => (
        <Text
          key={p.id}
          accessibilityRole="tab"
          accessibilityState={{ selected: p === chosen }}
          onPress={() => {
            Animated.spring(place, { toValue: i, useNativeDriver: true, bounciness: 4, speed: 16 }).start();
            onChoose(p);
          }}
          style={[styles.part, p === chosen && styles.partOn]}>
          {p.name}
        </Text>
      ))}
    </View>
  );
}

type RowProps = { payment: Payment; first: boolean; hidden: boolean; open: boolean; onPress: () => void };

function Row({ payment: p, first, hidden, open, onPress }: RowProps) {
  return (
    <View style={!first && styles.border}>
      <View
        style={styles.row}
        accessible
        accessibilityRole="button"
        accessibilityState={{ expanded: open }}
        accessibilityLabel={`${p.who}, ${hidden ? 'amount hidden' : money(p.amount, true)}, ${dayText(p.day)}`}
        onStartShouldSetResponder={() => true}
        onResponderTerminationRequest={() => true}
        onResponderRelease={onPress}
        onAccessibilityTap={onPress}>
        <View style={[styles.coin, sunk(0.55)]}>
          <Text style={styles.letter}>{p.who[0]}</Text>
        </View>
        <View style={styles.grow}>
          <Text style={styles.who} numberOfLines={1}>
            {p.who}
          </Text>
          <Text style={styles.when}>{dayText(p.day)}</Text>
        </View>
        <Text style={styles.amount}>{hidden ? '•••' : money(p.amount, true)}</Text>
      </View>
      {open && (
        <View style={styles.more}>
          <Text style={styles.when}>{p.kind}</Text>
          <Text style={styles.when}>{p.note ?? 'No note'}</Text>
        </View>
      )}
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: GROUND },
  // what scrolls away ends below the clock of the phone
  cap: { position: 'absolute', top: 0, left: 0, right: 0, height: 50, experimental_backgroundImage: `linear-gradient(${GROUND} 68%, ${GROUND}00)` },
  // the app draws behind the system bars: keep clear of them
  page: { paddingTop: 48, paddingBottom: 44, paddingHorizontal: 20, gap: 24 },
  wide: { flexDirection: 'row', paddingTop: 32, paddingHorizontal: 40, gap: 32 },
  half: { flex: 1 },
  block: { gap: 18 },
  line: { flexDirection: 'row', alignItems: 'center', gap: 12 },
  grow: { flex: 1 },
  brand: { fontSize: 24, fontWeight: '700', color: INK, letterSpacing: -0.6 },
  eye: { height: 44, paddingHorizontal: 18, borderRadius: 22, justifyContent: 'center' },
  eyeText: { fontSize: 14, fontWeight: '600', color: INK },
  label: { fontSize: 15, color: SOFT },
  balance: { flex: 1, fontSize: 48, fontWeight: '300', color: INK, letterSpacing: -1.6, fontVariant: ['tabular-nums'] },
  change: { fontSize: 15, color: SOFT, fontVariant: ['tabular-nums'] },
  strong: { fontWeight: '600', color: INK },
  groove: { flexDirection: 'row', borderRadius: 22, padding: 5, height: 52 },
  slider: { position: 'absolute', left: 5, top: 5, height: 42, borderRadius: 18 },
  part: { flex: 1, height: 42, lineHeight: 42, textAlign: 'center', fontSize: 13, color: SOFT },
  partOn: { color: INK, fontWeight: '700' },
  heading: { fontSize: 20, fontWeight: '700', color: INK, letterSpacing: -0.4, marginTop: 6 },
  bleed: { marginHorizontal: -20, marginVertical: -12 },
  chips: { gap: 14, paddingHorizontal: 20, paddingVertical: 12 },
  chip: { height: 44, paddingHorizontal: 17, borderRadius: 22, justifyContent: 'center' },
  chipText: { fontSize: 14.5, fontWeight: '600', color: INK },
  list: { borderRadius: 30, paddingHorizontal: 18, paddingVertical: 6 },
  border: { borderTopWidth: 1, borderTopColor: '#1C283312' },
  row: { flexDirection: 'row', alignItems: 'center', gap: 14, paddingVertical: 12, minHeight: 64 },
  coin: { width: 42, height: 42, borderRadius: 21, alignItems: 'center', justifyContent: 'center' },
  letter: { fontSize: 16, fontWeight: '600', color: INK },
  who: { fontSize: 16, fontWeight: '600', color: INK },
  when: { fontSize: 14, color: SOFT },
  amount: { fontSize: 16, color: INK, fontVariant: ['tabular-nums'] },
  more: { flexDirection: 'row', justifyContent: 'space-between', gap: 12, paddingLeft: 56, paddingBottom: 14 },
  foot: { fontSize: 13, color: SOFT, textAlign: 'center' },
});
