import { useEffect } from 'react';
import { Pressable, Text, View } from 'react-native';

export function Screen({ name, title, children }) {
  useEffect(() => {
    console.log(`shown ${name} global=${globalThis.mateOwner ?? 'none'} at=${Date.now()}`);
    globalThis.mateOwner = name;
  }, [name]);
  return (
    <View style={{ flex: 1, backgroundColor: 'white', padding: 20 }}>
      <Text style={{ fontSize: 28 }}>{title}</Text>
      {children}
    </View>
  );
}

export const Line = ({ children }) => <Text style={{ fontSize: 16, marginTop: 8 }}>{children}</Text>;

export const Button = ({ label, onPress }) => (
  <Pressable onPress={onPress} style={{ backgroundColor: '#22448a', padding: 14, marginTop: 12 }}>
    <Text style={{ color: 'white', fontSize: 18 }}>{label}</Text>
  </Pressable>
);
