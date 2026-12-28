// Bundles the view into a classic-script IIFE — the sandboxed frame evals a
// single file, loaded as a classic script rather than a module.
const esbuild = require('esbuild');

esbuild.build({
  bundle: true,
  format: 'iife',
  platform: 'browser',
  target: 'es2020',
  minify: true,
  logLevel: 'info',
  entryPoints: ['src/table.tsx'],
  outfile: '../view/table.js',
}).catch(() => process.exit(1));
