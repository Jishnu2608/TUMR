// POC-03: both projects use the React Native packages of sample-app/Maison-Vale-React_Native (0.88.1),
// so nothing is installed here. The folder stays outside `host/`: TUMR takes a folder with
// `package.json` for a React Native project.
const path = require('path');
const sample = path.resolve(__dirname, '../../../../sample-app/Maison-Vale-React_Native');
const modules = path.join(sample, 'node_modules');
const { getDefaultConfig, mergeConfig } = require(require.resolve('@react-native/metro-config', { paths: [sample] }));

module.exports = mergeConfig(getDefaultConfig(__dirname), {
  projectRoot: __dirname,
  watchFolders: [modules],
  resolver: { nodeModulesPaths: [modules], disableHierarchicalLookup: true },
});
