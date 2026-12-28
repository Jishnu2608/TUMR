import React, { ReactNode, useRef } from 'react';
import { Animated, Pressable, StyleProp, ViewStyle } from 'react-native';

import { shade } from './shop';

/** Modelled clay: light from the upper left, a dark belly below, a soft shadow on the ground. */
export function clay(color: string, depth = 1): ViewStyle {
  return {
    backgroundColor: color,
    boxShadow: [
      { offsetX: 0, offsetY: 10 * depth, blurRadius: 22 * depth, color: '#4A2E2438' },
      { offsetX: -5 * depth, offsetY: -8 * depth, blurRadius: 14 * depth, color: `${shade(color, -0.42)}66`, inset: true },
      { offsetX: 5 * depth, offsetY: 7 * depth, blurRadius: 12 * depth, color: '#FFFFFF8C', inset: true },
    ],
  };
}

/** The same, pressed in with the thumb. */
export function dent(color: string): ViewStyle {
  return {
    backgroundColor: shade(color, -0.05),
    boxShadow: [
      { offsetX: 3, offsetY: 5, blurRadius: 9, color: `${shade(color, -0.5)}70`, inset: true },
      { offsetX: -3, offsetY: -4, blurRadius: 8, color: '#FFFFFFB0', inset: true },
    ],
  };
}

type Props = {
  label: string;
  onPress: () => void;
  style?: StyleProp<ViewStyle>;
  selected?: boolean;
  role?: 'button' | 'radio';
  children: ReactNode;
};

/** Gives way under the finger and comes back with a little bounce. */
export function Lump({ label, onPress, style, selected, role = 'button', children }: Props) {
  const size = useRef(new Animated.Value(1)).current;
  const to = (v: number) => Animated.spring(size, { toValue: v, useNativeDriver: true, speed: 40, bounciness: v === 1 ? 14 : 0 }).start();
  return (
    <Pressable
      accessibilityRole={role}
      accessibilityLabel={label}
      accessibilityState={selected === undefined ? undefined : { selected, checked: role === 'radio' ? selected : undefined }}
      onPress={onPress}
      onPressIn={() => to(0.93)}
      onPressOut={() => to(1)}>
      <Animated.View style={[style, { transform: [{ scale: size }] }]}>{children}</Animated.View>
    </Pressable>
  );
}
