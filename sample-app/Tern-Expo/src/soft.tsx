import { ReactNode, useRef } from 'react';
import { Animated, Pressable, StyleProp, ViewStyle } from 'react-native';

export const GROUND = '#E3E8EE';
export const INK = '#1C2833';
export const SOFT = '#53606D';
export const BILL = '#CC3D2B';

/** Out of the surface: light from the upper left, shadow to the lower right. */
export function raised(depth = 1): ViewStyle {
  return {
    backgroundColor: GROUND,
    boxShadow: [
      { offsetX: -6 * depth, offsetY: -6 * depth, blurRadius: 13 * depth, color: '#FFFFFF' },
      { offsetX: 7 * depth, offsetY: 7 * depth, blurRadius: 15 * depth, color: '#AEBAC7' },
    ],
  };
}

/** Into the surface. */
export function sunk(depth = 1): ViewStyle {
  return {
    backgroundColor: GROUND,
    boxShadow: [
      { offsetX: 4 * depth, offsetY: 4 * depth, blurRadius: 8 * depth, color: '#B0BCC9', inset: true },
      { offsetX: -4 * depth, offsetY: -4 * depth, blurRadius: 8 * depth, color: '#FFFFFF', inset: true },
    ],
  };
}

type Props = { label: string; onPress: () => void; style?: StyleProp<ViewStyle>; selected?: boolean; children: ReactNode };

/** Raised at rest, pressed in when chosen. */
export function Key({ label, onPress, style, selected, children }: Props) {
  const size = useRef(new Animated.Value(1)).current;
  const to = (toValue: number) => Animated.timing(size, { toValue, duration: 90, useNativeDriver: true }).start();
  return (
    <Pressable
      accessibilityRole="button"
      accessibilityLabel={label}
      accessibilityState={selected === undefined ? undefined : { selected }}
      onPress={onPress}
      onPressIn={() => to(0.96)}
      onPressOut={() => to(1)}>
      <Animated.View style={[selected ? sunk(0.7) : raised(0.55), style, { transform: [{ scale: size }] }]}>{children}</Animated.View>
    </Pressable>
  );
}
