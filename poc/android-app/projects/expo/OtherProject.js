import { requireNativeModule } from 'expo';
import { File, Paths } from 'expo-file-system';
import { useState } from 'react';
import { Button, Line, Screen } from './ui';

/** A second Expo project: can it see the first one's file, and what happens without a module? */
export default function OtherProject() {
  const [haptics, setHaptics] = useState('not used');
  const note = new File(Paths.document, 'note.txt');

  const guarded = () => {
    try {
      requireNativeModule('ExpoHaptics');
      setHaptics('found');
    } catch (e) {
      setHaptics(e.message);
    }
  };

  return (
    <Screen name="F" title="Other Expo project">
      <Line>Other project's file: {note.exists ? note.textSync() : 'not visible'}</Line>
      <Line>Haptics: {haptics}</Line>
      <Button label="Use haptics" onPress={guarded} />
      <Button label="Unguarded haptics" onPress={() => requireNativeModule('ExpoHaptics')} />
    </Screen>
  );
}
