// POC-10: which native modules does a project need, and does this Mate build have them?
//
//   node scripts/modules.mjs use stepper@1.0.0 [battery-lite@1.0.0 ...]   choose the host's extra modules
//   node scripts/modules.mjs check projects/<name>                        does the project fit? exit 1 = no
//
// Expo's own autolinking tool lists the native modules, for the host and for a project alike.
import { execFileSync } from 'node:child_process';
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const tool = path.join(root, 'node_modules/expo-modules-autolinking/bin/expo-modules-autolinking.js');
const lock = path.join(root, 'host/app/src/main/assets/native-modules.json');
const json = (file) => JSON.parse(readFileSync(file, 'utf8'));

function nativeModules(project) {
  const deps = json(path.join(project, 'package.json')).dependencies ?? {};
  const found = { 'react-native': json(path.join(root, 'node_modules/react-native/package.json')).version };
  if (project !== root && deps['react-native']) found['react-native'] = deps['react-native'];
  if (!deps.expo) return found;
  const out = execFileSync('node', [tool, 'resolve', '--platform', 'android', '--json'], { cwd: project, encoding: 'utf8' });
  for (const m of JSON.parse(out).modules) found[m.packageName] = m.packageVersion;
  return found;
}

/** Copies modules into `<folder>` with the name Node looks for; the project or host then owns them. */
function place(specs, folder) {
  for (const spec of specs) {
    const [name] = spec.split('@');
    const target = path.join(folder, name);
    rmSync(target, { recursive: true, force: true });
    mkdirSync(folder, { recursive: true });
    cpSync(path.join(root, 'native-modules', spec), target, { recursive: true });
  }
}

const sameMajor = (a, b) => a.split('.')[0] === b.split('.')[0];
const sameMinor = (a, b) => a.split('.').slice(0, 2).join() === b.split('.').slice(0, 2).join();

const [command, ...args] = process.argv.slice(2);
if (command === 'use') {
  rmSync(path.join(root, 'modules'), { recursive: true, force: true }); // only copies live here
  place(args, path.join(root, 'modules'));
  writeFileSync(lock, JSON.stringify(nativeModules(root), null, 2) + '\n');
  console.log('host has:', args.join(' ') || 'no extra modules');
} else if (command === 'check') {
  const project = path.resolve(args[0]);
  const own = Object.entries(json(path.join(project, 'package.json')).dependencies)
    .map(([name, version]) => `${name}@${version}`)
    .filter((spec) => existsSync(path.join(root, 'native-modules', spec)));
  place(own, path.join(project, 'node_modules'));
  const host = json(lock);
  const problems = Object.entries(nativeModules(project)).flatMap(([name, version]) => {
    if (!host[name]) return [`missing: ${name} ${version}`];
    const ok = name === 'react-native' ? sameMinor(version, host[name]) : sameMajor(version, host[name]);
    return ok ? [] : [`wrong version: ${name} ${version}, Mate has ${host[name]}`];
  });
  console.log(`${path.basename(project)}: ${problems.length ? problems.join('; ') : 'fits'}`);
  process.exitCode = problems.length ? 1 : 0;
}
