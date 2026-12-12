import Constants from 'expo-constants';
import { File, Paths } from 'expo-file-system';
import { activateKeepAwakeAsync } from 'expo-keep-awake';
import { useState } from 'react';
import { Button, Line, Screen } from './ui';

export default function Notes() {
  const [file, setFile] = useState('not used');
  const [awake, setAwake] = useState('not used');

  const saveFile = () => {
    const note = new File(Paths.document, 'note.txt');
    note.create({ overwrite: true });
    note.writeSync('from Expo Notes');
    setFile(note.textSync());
  };

  return (
    <Screen name="E" title="Expo edit 10">
      <Line>App name: {Constants.expoConfig?.name ?? 'none'}</Line>
      <Line>Environment: {Constants.executionEnvironment}</Line>
      <Line>File: {file}</Line>
      <Line>Keep awake: {awake}</Line>
      <Button label="Save a file" onPress={saveFile} />
      <Button label="Stay awake" onPress={() => activateKeepAwakeAsync().then(() => setAwake('on'), (e) => setAwake(`failed: ${e.message}`))} />
    </Screen>
  );
}
