const path = require('path');
const sample = path.resolve(__dirname, '../../../../sample-app/sample-react-native');
module.exports = { presets: [require.resolve('@react-native/babel-preset', { paths: [sample] })] };
