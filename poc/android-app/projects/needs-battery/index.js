import { level } from 'battery-lite';
import { registerRootComponent } from 'expo';
import { useState } from 'react';
import { Button, Line, Screen } from '../expo/ui';

function App() {
  const [value, setValue] = useState('not used');
  return (
    <Screen name="C" title="Battery project">
      <Line>Result: {value}</Line>
      <Button label="Use module" onPress={() => setValue(String(level()))} />
    </Screen>
  );
}

registerRootComponent(App);
