import { advance } from 'stepper';
import { registerRootComponent } from 'expo';
import { useState } from 'react';
import { Button, Line, Screen } from '../expo/ui';

function App() {
  const [value, setValue] = useState('not used');
  return (
    <Screen name="D" title="Stepper 2 project">
      <Line>Result: {value}</Line>
      <Button label="Use module" onPress={() => setValue(String(advance(5)))} />
    </Screen>
  );
}

registerRootComponent(App);
