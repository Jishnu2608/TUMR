const { getDefaultConfig, mergeConfig } = require('@react-native/metro-config');

/**
 * Metro configuration
 * https://reactnative.dev/docs/metro
 *
 * @type {import('@react-native/metro-config').MetroConfig}
 */
const config = {
  // Metro's cache does not notice a changed babel.config.js: change this text together with it
  cacheVersion: 'react-refresh-plugin',
};

module.exports = mergeConfig(getDefaultConfig(__dirname), config);
