// Shared by the POC-10 projects: they use ../expo/ui.js and the linked Expo packages
const path = require('path');
const { getDefaultConfig } = require('expo/metro-config');

module.exports = (root) => {
  const config = getDefaultConfig(root);
  config.watchFolders = [...config.watchFolders, path.resolve(__dirname, 'expo')];
  return config;
};
