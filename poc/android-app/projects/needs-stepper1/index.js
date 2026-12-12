import { step } from 'stepper';
import { registerRootComponent } from 'expo';
import { useState } from 'react';
import { Button, Line, Screen } from '../expo/ui';

function App() {
  const [value, setValue] = useState('not used');
  return (
    <Screen name="S" title="Stepper 1 project">
      <Line>Result: {value}</Line>
      <Button label="Use module" onPress={() => setValue(String(step()))} />
    </Screen>
  );
}

registerRootComponent(App);
