import React, { useState } from 'react';
import { FlatList, Platform, Text } from 'react-native';
import { Button, Screen, useSignals } from './shared';

export default function List() {
  const [items, setItems] = useState(['one', 'two']);
  const v = Platform.constants.reactNativeVersion;
  useSignals('B');
  return (
    <Screen title="List edit 2">
      <Text style={{ color: 'black' }}>Native RN {v.major}.{v.minor}.{v.patch}</Text>
      <Button label="Add item" onPress={() => setItems([...items, `item ${items.length + 1}`])} />
      <Button label="Throw in B" onPress={() => { throw new Error('POC-03 error in B'); }} />
      <FlatList data={items} keyExtractor={(x) => x} renderItem={({ item }) => <Text style={{ fontSize: 20, color: 'black' }}>{item}</Text>} />
    </Screen>
  );
}
