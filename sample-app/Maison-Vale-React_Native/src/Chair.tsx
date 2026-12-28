import React, { useMemo } from 'react';
import { Animated, StyleSheet, View, ViewStyle } from 'react-native';

import { clay } from './clay';
import { Fabric, Legs, shade } from './shop';

export const WIDTH = 300;
export const HEIGHT = 330;

type Box = { x: number; y: number; w: number; h: number; r: number };

const mirror = (b: Box): Box => ({ ...b, x: WIDTH - b.x - b.w });

/** What the cloth looks like from close up; drawn over a cushion and cut to its shape. */
function Weave({ fabric, box }: { fabric: Fabric; box: Box }) {
  const cloth: ViewStyle | null = useMemo(() => {
    const dark = shade(fabric.color, -0.3);
    if (fabric.weave === 'rib') return { experimental_backgroundImage: `linear-gradient(90deg, ${dark}4D 0px, ${dark}4D 4px, #FFFFFF14 5px, #FFFFFF14 11px)`, experimental_backgroundSize: '11px 100%' };
    if (fabric.weave === 'velvet') return { experimental_backgroundImage: 'linear-gradient(115deg, #FFFFFF00 20%, #FFFFFF45 42%, #FFFFFF00 58%, #00000022 100%)' };
    // loops of two sizes: where they meet no pattern repeats soon
    if (fabric.weave === 'boucle')
      return {
        experimental_backgroundImage: `radial-gradient(circle at 40% 35%, #FFFFFF80 0%, #FFFFFF00 55%), radial-gradient(circle at 60% 65%, ${dark}40 0%, ${dark}00 60%)`,
        experimental_backgroundSize: '9px 8px, 13px 11px',
      };
    return null;
  }, [fabric]);
  return cloth && <View style={[StyleSheet.absoluteFill, { borderRadius: box.r }, cloth]} />;
}

const BACK: Box = { x: 46, y: 12, w: 208, h: 196, r: 74 };
const ARM: Box = { x: 12, y: 112, w: 58, h: 138, r: 29 };
const SEAT: Box = { x: 54, y: 164, w: 192, h: 62, r: 30 };
const BASE: Box = { x: 34, y: 206, w: 232, h: 50, r: 25 };
const FRONT_LEG: Box = { x: 46, y: 244, w: 19, h: 66, r: 9 };
const BACK_LEG: Box = { x: 70, y: 238, w: 15, h: 52, r: 7 };

/**
 * A chair of rounded lumps, each at its own depth. Turning moves the near ones one way and the far
 * ones the other, which is enough for the eye.
 */
export function Chair({ fabric, leg, turn }: { fabric: Fabric; leg: Legs; turn: Animated.Value }) {
  const at = (depth: number) => ({ transform: [{ translateX: turn.interpolate({ inputRange: [-1, 1], outputRange: [-depth, depth] }) }] });
  const part = (key: string, b: Box, depth: number, color: string, weave = false, bulge = 1) => (
    <Animated.View key={key} style={[styles.part, { left: b.x, top: b.y, width: b.w, height: b.h, borderRadius: b.r }, clay(color, bulge), at(depth)]}>
      {weave && <Weave fabric={fabric} box={b} />}
    </Animated.View>
  );
  const c = fabric.color;
  const dark = shade(c, -0.16);
  return (
    <Animated.View style={{ width: WIDTH, height: HEIGHT, transform: [{ scaleX: turn.interpolate({ inputRange: [-1, 0, 1], outputRange: [0.86, 1, 0.86] }) }] }}>
      <View style={styles.ground} />
      {part('bl1', BACK_LEG, -46, shade(leg.color, -0.2), false, 0.4)}
      {part('bl2', mirror(BACK_LEG), -46, shade(leg.color, -0.2), false, 0.4)}
      {part('back2', { ...BACK, y: BACK.y + 8 }, -44, dark)}
      {part('back', BACK, -26, c, true)}
      {[90, 145, 200].map(x => (
        <Animated.View key={x} style={[styles.part, styles.button, { left: x, top: x === 145 ? 72 : 88 }, clay(dark, 0.22), at(-24)]} />
      ))}
      {part('arm1b', ARM, -22, dark)}
      {part('arm2b', mirror(ARM), -22, dark)}
      {part('base', BASE, 6, dark)}
      {part('seat', SEAT, 14, shade(c, 0.06), true)}
      {part('fl1', FRONT_LEG, 34, leg.color, false, 0.5)}
      {part('fl2', mirror(FRONT_LEG), 34, leg.color, false, 0.5)}
      {part('arm1', ARM, 26, c, true)}
      {part('arm2', mirror(ARM), 26, c, true)}
    </Animated.View>
  );
}

const styles = StyleSheet.create({
  part: { position: 'absolute' },
  button: { width: 11, height: 11, borderRadius: 6 },
  ground: {
    position: 'absolute',
    left: 0,
    top: 276,
    width: WIDTH,
    height: 54,
    experimental_backgroundImage: 'radial-gradient(ellipse at center, #3A241C66 0%, #3A241C2E 45%, #3A241C00 70%)',
  },
});
