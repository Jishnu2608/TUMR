import React, { useEffect } from 'react';
import { Pressable, Text, View } from 'react-native';

/** Says in the log when a project is drawn, and ticks every second: a tick after closing is a leak. */
export function useSignals(name) {
  useEffect(() => {
    const other = globalThis.mateOwner;
    console.log(`shown ${name} global=${other ?? "none"} at=${Date.now()}`);
    globalThis.mateOwner = name;
    const timer = setInterval(() => console.log(`tick ${name}`), 1000);
    return () => clearInterval(timer);
  }, [name]);
}

export function Button({ label, onPress }) {
  return (
    <Pressable onPress={onPress} style={{ backgroundColor: '#22448a', padding: 14, marginVertical: 8 }}>
      <Text style={{ color: 'white', fontSize: 18 }}>{label}</Text>
    </Pressable>
  );
}

export function Screen({ title, children }) {
  return (
    <View style={{ flex: 1, backgroundColor: 'white', padding: 20 }}>
      <Text style={{ fontSize: 28, color: 'black' }}>{title}</Text>
      {children}
    </View>
  );
}
