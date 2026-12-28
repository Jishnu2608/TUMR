import React, { useEffect, useMemo, useRef, useState } from 'react';
import { AccessibilityInfo, Animated, BackHandler, Easing, PanResponder, Pressable, ScrollView, StatusBar, StyleSheet, Text, useWindowDimensions, View } from 'react-native';

import { Chair, HEIGHT, WIDTH } from './src/Chair';
import { clay, dent, Lump } from './src/clay';
import { chair, dayText, euros, fabrics, legs, openDays, shade, times, total } from './src/shop';

const INK = '#3B2A24';
const SOFT = '#6E564C';
const BUTTER = '#F7C65B';

type Visit = { day: string; time: string };

export default function App() {
  const { width, height } = useWindowDimensions();
  const [fabric, setFabric] = useState(fabrics[0]);
  const [leg, setLeg] = useState(legs[0]);
  const [count, setCount] = useState(1);
  const [liked, setLiked] = useState(false);
  const [open, setOpen] = useState(false);
  const [visit, setVisit] = useState<Visit | null>(null);
  const [stage, setStage] = useState({ w: 0, h: 0 });

  // the room takes the mood of the cloth
  const paint = useRef(new Animated.Value(1)).current;
  const rooms = useRef([fabric.room, fabric.room]);
  const bounce = useRef(new Animated.Value(1)).current;
  const choose = (next: typeof fabric) => {
    if (next === fabric) return;
    rooms.current = [fabric.room, next.room];
    paint.setValue(0);
    Animated.timing(paint, { toValue: 1, duration: 450, useNativeDriver: false }).start();
    bounce.setValue(0.93);
    Animated.spring(bounce, { toValue: 1, useNativeDriver: true, bounciness: 16, speed: 12 }).start();
    setFabric(next);
    AccessibilityInfo.announceForAccessibility(`${next.name}, ${euros(total(next, leg, count))}`);
  };
  const room = paint.interpolate({ inputRange: [0, 1], outputRange: rooms.current });

  const turn = useRef(new Animated.Value(0)).current;
  const angle = useRef(0);
  const rest = (to: number) => {
    angle.current = Math.max(-1, Math.min(1, to));
    Animated.spring(turn, { toValue: angle.current, useNativeDriver: true, bounciness: 6 }).start();
  };
  const pull = useMemo(
    () =>
      PanResponder.create({
        onMoveShouldSetPanResponder: (_, g) => Math.abs(g.dx) > 6 && Math.abs(g.dx) > Math.abs(g.dy),
        onPanResponderMove: (_, g) => {
          const raw = angle.current + g.dx / 130;
          // it gives a little beyond the end, like clay
          turn.setValue(Math.abs(raw) > 1 ? Math.sign(raw) * (1 + (Math.abs(raw) - 1) * 0.2) : raw);
        },
        onPanResponderRelease: (_, g) => rest(angle.current + g.dx / 130),
        onPanResponderTerminate: (_, g) => rest(angle.current + g.dx / 130),
      }),
    // both live as long as the screen
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [],
  );

  const price = total(fabric, leg, count);
  const wide = width > height;
  const fit = stage.w ? Math.min(1.25, stage.w / (WIDTH + 40), stage.h / (HEIGHT + 6)) : 0;
  const lump = shade(fabric.room, 0.45);

  return (
    <Animated.View style={[styles.screen, { backgroundColor: room }]}>
      <StatusBar barStyle="dark-content" />
      <View style={[styles.page, wide && styles.wide]}>
        <View style={styles.show}>
          <View style={styles.head}>
            <Text style={styles.brand}>Maison Vale</Text>
            <Lump label={liked ? 'Remove from favourites' : 'Add to favourites'} selected={liked} onPress={() => setLiked(!liked)} style={[styles.round, clay(liked ? '#E8697B' : lump, 0.6)]}>
              <Text style={[styles.heart, { color: liked ? '#FFFFFF' : SOFT }]}>{liked ? '♥' : '♡'}</Text>
            </Lump>
          </View>
          <View
            style={styles.stage}
            onLayout={e => setStage({ w: e.nativeEvent.layout.width, h: e.nativeEvent.layout.height })}
            accessible
            accessibilityRole="adjustable"
            accessibilityLabel={`${chair.name}, ${fabric.name}, ${leg.name} legs`}
            accessibilityHint="Swipe up or down to turn the chair"
            accessibilityActions={[{ name: 'increment' }, { name: 'decrement' }]}
            onAccessibilityAction={e => rest(angle.current + (e.nativeEvent.actionName === 'increment' ? 0.5 : -0.5))}
            {...pull.panHandlers}>
            {fit > 0 && (
              <View style={{ transform: [{ scale: fit }] }}>
                <Animated.View style={{ transform: [{ scale: bounce }] }}>
                  <Chair fabric={fabric} leg={leg} turn={turn} />
                </Animated.View>
              </View>
            )}
          </View>
        </View>

        <View style={[styles.panel, clay(lump, 1.1), wide && styles.side]}>
          <View style={styles.line}>
            <View style={styles.grow}>
              <Text style={styles.name}>{chair.name}</Text>
              <Text style={styles.small}>
                {chair.kind}, {chair.size}
              </Text>
            </View>
            <Text style={styles.price}>{euros(price)}</Text>
          </View>

          <View style={styles.swatches} accessibilityRole="radiogroup" accessibilityLabel="Fabric">
            {fabrics.map(f => (
              <Lump key={f.id} role="radio" label={f.name} selected={f === fabric} onPress={() => choose(f)} style={[styles.ring, f === fabric ? dent(lump) : null]}>
                <View style={[styles.swatch, clay(f.color, 0.55)]} />
              </Lump>
            ))}
          </View>
          <Text style={styles.cloth}>{fabric.name}</Text>
          <Text style={styles.small}>{fabric.about}</Text>

          <View style={[styles.trough, dent(lump)]} accessibilityRole="radiogroup" accessibilityLabel="Legs">
            {legs.map(l => (
              <Lump key={l.id} role="radio" label={`${l.name} legs`} selected={l === leg} onPress={() => setLeg(l)} style={[styles.leg, l === leg && clay('#FFFFFF', 0.5)]}>
                <View style={[styles.wood, { backgroundColor: l.color }]} />
                <Text style={styles.option}>{l.name}</Text>
              </Lump>
            ))}
          </View>

          <View style={styles.line}>
            <View style={[styles.counter, dent(lump)]}>
              <Lump label="One chair less" onPress={() => setCount(Math.max(1, count - 1))} style={[styles.step, clay('#FFFFFF', 0.45)]}>
                <Text style={styles.sign}>−</Text>
              </Lump>
              <Text style={styles.count} accessibilityLabel={`${count} ${count === 1 ? 'chair' : 'chairs'}`}>
                {count}
              </Text>
              <Lump label="One chair more" onPress={() => setCount(Math.min(8, count + 1))} style={[styles.step, clay('#FFFFFF', 0.45)]}>
                <Text style={styles.sign}>+</Text>
              </Lump>
            </View>
            <View style={styles.grow}>
              <Lump label={visit ? 'Your reservation' : 'Reserve'} onPress={() => setOpen(true)} style={[styles.reserve, clay(visit ? '#8FC08A' : BUTTER, 0.9)]}>
                <Text style={styles.reserveText}>{visit ? 'Reserved' : 'Reserve'}</Text>
              </Lump>
            </View>
          </View>
        </View>
      </View>
      <Sheet
        open={open}
        color={shade(fabric.room, 0.3)}
        what={`${count} × ${chair.name}, ${fabric.name}, ${leg.name} legs`}
        price={euros(price)}
        visit={visit}
        onVisit={setVisit}
        onClose={() => setOpen(false)}
      />
    </Animated.View>
  );
}

type SheetProps = { open: boolean; color: string; what: string; price: string; visit: Visit | null; onVisit: (v: Visit | null) => void; onClose: () => void };

/** The showroom keeps the chair; a day and a time are all it needs. */
function Sheet({ open, color, what, price, visit, onVisit, onClose }: SheetProps) {
  const days = useMemo(() => openDays(new Date(), 6).map(dayText), []);
  const [day, setDay] = useState(days[0]);
  const [time, setTime] = useState(times[1]);
  const [shown, setShown] = useState(open);
  const up = useRef(new Animated.Value(0)).current;

  useEffect(() => {
    if (open) setShown(true);
    Animated.timing(up, { toValue: open ? 1 : 0, duration: open ? 380 : 220, easing: open ? Easing.out(Easing.back(1.1)) : Easing.in(Easing.quad), useNativeDriver: true }).start(({ finished }) => {
      if (finished && !open) setShown(false);
    });
    if (!open) return;
    const back = BackHandler.addEventListener('hardwareBackPress', () => {
      onClose();
      return true;
    });
    return () => back.remove();
  }, [open, onClose, up]);

  if (!shown) return null;
  const chip = (text: string, on: boolean, press: () => void) => (
    <Lump key={text} role="radio" label={text} selected={on} onPress={press} style={[styles.chip, on ? clay(BUTTER, 0.5) : dent(color)]}>
      <Text style={styles.option}>{text}</Text>
    </Lump>
  );
  return (
    <View style={StyleSheet.absoluteFill} accessibilityViewIsModal>
      <Animated.View style={[StyleSheet.absoluteFill, styles.veil, { opacity: up.interpolate({ inputRange: [0, 1], outputRange: [0, 1], extrapolate: 'clamp' }) }]}>
        <Pressable style={styles.grow} accessibilityLabel="Close" onPress={onClose} />
      </Animated.View>
      <Animated.View style={[styles.sheet, clay(color, 1.2), { transform: [{ translateY: up.interpolate({ inputRange: [0, 1], outputRange: [620, 0] }) }] }]}>
        <ScrollView contentContainerStyle={styles.sheetIn} bounces={false}>
          <Text style={styles.name}>{visit ? 'It is waiting for you' : 'See it, then decide'}</Text>
          <Text style={styles.small}>
            {what}, {price}
          </Text>
          {visit ? (
            <View style={[styles.ticket, dent(color)]}>
              <Text style={styles.price}>{visit.day}</Text>
              <Text style={styles.cloth}>{visit.time}, showroom Maison Vale</Text>
            </View>
          ) : (
            <>
              <Text style={styles.cloth}>Day</Text>
              <View style={styles.chips}>{days.map(d => chip(d, d === day, () => setDay(d)))}</View>
              <Text style={styles.cloth}>Time</Text>
              <View style={styles.chips}>{times.map(t => chip(t, t === time, () => setTime(t)))}</View>
            </>
          )}
          <Lump
            label={visit ? 'Cancel the reservation' : 'Hold it for me'}
            onPress={() => {
              onVisit(visit ? null : { day, time });
              if (visit) onClose();
            }}
            style={[styles.reserve, clay(visit ? '#FFFFFF' : BUTTER, 0.9)]}>
            <Text style={styles.reserveText}>{visit ? 'Cancel the reservation' : 'Hold it for me'}</Text>
          </Lump>
          <Text style={[styles.small, styles.middle]}>A sample shop: nothing is ordered or paid.</Text>
        </ScrollView>
      </Animated.View>
    </View>
  );
}

const styles = StyleSheet.create({
  screen: { flex: 1 },
  // React Native 0.88 draws behind the system bars and no longer says how high they are
  page: { flex: 1, paddingTop: 44, paddingBottom: 30, paddingHorizontal: 16 },
  wide: { flexDirection: 'row', alignItems: 'center', paddingTop: 30, paddingBottom: 20, paddingHorizontal: 40, gap: 24 },
  side: { flex: 1.1 },
  show: { flex: 1, alignSelf: 'stretch' },
  head: { flexDirection: 'row', alignItems: 'center', justifyContent: 'space-between', paddingHorizontal: 6 },
  brand: { fontFamily: 'serif', fontSize: 26, color: INK, letterSpacing: -0.4 },
  round: { width: 48, height: 48, borderRadius: 24, alignItems: 'center', justifyContent: 'center' },
  heart: { fontSize: 23, lineHeight: 28 },
  stage: { flex: 1, alignItems: 'center', justifyContent: 'center' },
  panel: { borderRadius: 38, padding: 20, gap: 4 },
  line: { flexDirection: 'row', alignItems: 'center', gap: 14 },
  grow: { flex: 1 },
  name: { fontSize: 27, fontWeight: '700', color: INK, letterSpacing: -0.5 },
  price: { fontSize: 27, fontWeight: '700', color: INK, fontVariant: ['tabular-nums'], letterSpacing: -0.5 },
  small: { fontSize: 14, lineHeight: 20, color: SOFT },
  middle: { textAlign: 'center' },
  swatches: { flexDirection: 'row', justifyContent: 'space-between', marginTop: 12 },
  ring: { width: 60, height: 60, borderRadius: 30, alignItems: 'center', justifyContent: 'center' },
  swatch: { width: 44, height: 44, borderRadius: 22 },
  cloth: { fontSize: 17, fontWeight: '600', color: INK, marginTop: 8 },
  trough: { flexDirection: 'row', borderRadius: 24, padding: 5, marginVertical: 12, justifyContent: 'space-between' },
  leg: { flexDirection: 'row', alignItems: 'center', gap: 8, height: 44, paddingHorizontal: 14, borderRadius: 20 },
  wood: { width: 16, height: 16, borderRadius: 8 },
  option: { fontSize: 15, fontWeight: '600', color: INK },
  counter: { flexDirection: 'row', alignItems: 'center', borderRadius: 28, padding: 5 },
  step: { width: 46, height: 46, borderRadius: 23, alignItems: 'center', justifyContent: 'center' },
  sign: { fontSize: 24, lineHeight: 29, color: INK },
  count: { minWidth: 34, textAlign: 'center', fontSize: 19, fontWeight: '700', color: INK },
  reserve: { height: 58, borderRadius: 29, alignItems: 'center', justifyContent: 'center' },
  reserveText: { fontSize: 18, fontWeight: '700', color: INK },
  veil: { backgroundColor: '#3A241C59' },
  sheet: { position: 'absolute', left: 8, right: 8, bottom: 14, maxHeight: '90%', borderRadius: 40 },
  sheetIn: { padding: 24, gap: 6 },
  chips: { flexDirection: 'row', flexWrap: 'wrap', gap: 9, marginBottom: 8 },
  chip: { height: 46, paddingHorizontal: 16, borderRadius: 23, justifyContent: 'center' },
  ticket: { borderRadius: 28, padding: 20, marginVertical: 12 },
});
