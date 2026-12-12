import { registerRootComponent } from 'expo';
import Hardware from 'hardware-lite';
import { useState } from 'react';
import { PermissionsAndroid, Vibration } from 'react-native';
import { Button, Line, Screen } from '../expo/ui';

const P = PermissionsAndroid.PERMISSIONS;

/** Asks for the permission as any React Native app does, then uses the hardware. */
async function withPermission(permission, use) {
  const answer = await PermissionsAndroid.request(permission);
  if (answer !== PermissionsAndroid.RESULTS.GRANTED) return answer;
  return `ok ${(await use()) ?? ''}`.trim();
}

const tests = {
  Camera: () => withPermission(P.CAMERA, async () => {
    const result = await Hardware.openCamera();
    Hardware.closeCamera();
    return result;
  }),
  Microphone: () => withPermission(P.RECORD_AUDIO, async () => `${await Hardware.recordSecond()} samples`),
  Sensor: async () => `ok ${await Hardware.sensorEvent()}`,
  Hold: () => withPermission(P.RECORD_AUDIO, async () => {
    Hardware.holdMicrophone();
    return 'holding';
  }),
  // POC-09: a careless project. It never closes the camera
  HoldCamera: () => withPermission(P.CAMERA, async () => Hardware.openCamera()),
  Crash: async () => Hardware.crashNatively(),
  Vibrate: async () => {
    Vibration.vibrate(300);
    return 'ok started';
  },
};

function App() {
  const [results, setResults] = useState({});
  const run = async (name) => {
    let result;
    try {
      result = await tests[name]();
    } catch (e) {
      result = `failed: ${e.message}`;
    }
    console.log(`rnhw ${name} ${result}`);
    setResults((r) => ({ ...r, [name]: result }));
  };
  return (
    <Screen name="H" title="RN hardware">
      {Object.keys(tests).map((name) => <Button key={name} label={`Test ${name}`} onPress={() => run(name)} />)}
      {Object.entries(results).map(([name, result]) => <Line key={name}>{`${name}: ${result}`}</Line>)}
    </Screen>
  );
}

registerRootComponent(App);
