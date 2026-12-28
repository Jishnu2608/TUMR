const path = require('path');
const sample = path.resolve(__dirname, '../../../../sample-app/Maison-Vale-React_Native');
module.exports = { presets: [require.resolve('@react-native/babel-preset', { paths: [sample] })] };
