import React, { useState } from 'react';
import { Text } from 'react-native';
import { Button, Screen, useSignals } from './shared';

export default function Counter() {
  const [count, setCount] = useState(0);
  useSignals('A');
  return (
    <Screen title="Counter edit 20">
      <Text style={{ fontSize: 20, color: 'black' }}>Count: {count}</Text>
      <Button label="Add one" onPress={() => setCount(count + 1)} />
      <Button label="Throw in A" onPress={() => { throw new Error('POC-03 error in A'); }} />
    </Screen>
  );
}
