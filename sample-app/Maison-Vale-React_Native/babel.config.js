module.exports = {
  presets: ['module:@react-native/babel-preset'],
  // Fast Refresh keeps what is on the screen only with this plugin. React Native 0.81 to 0.89.0
  // leave it out with Metro 0.83 and newer (fixed in 0.89.1: delete this block after the update).
  overrides: [
    {
      exclude: /node_modules/,
      env: { development: { plugins: ['react-refresh/babel'] } },
    },
  ],
};
