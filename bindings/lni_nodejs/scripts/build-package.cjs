'use strict'

const { spawnSync } = require('node:child_process')
const { mkdirSync, readFileSync, writeFileSync } = require('node:fs')
const { resolve } = require('node:path')

const { root } = require('./package-context.cjs')
const run = (command, args) => {
  const result = spawnSync(command, args, {
    cwd: root,
    stdio: 'inherit',
    shell: process.platform === 'win32',
    env: { ...process.env, CARGO_PROFILE_RELEASE_STRIP: 'symbols' },
  })
  if (result.error) throw result.error
  if (result.status !== 0) process.exit(result.status ?? 1)
}
mkdirSync(resolve(root, 'generated'), { recursive: true })
// napi-rs CLI 3 forwards arguments after `--` to cargo.
run('napi', [
  'build',
  '--platform',
  '--dts',
  'generated/index.d.ts',
  '--js',
  'native.js',
  ...process.argv.slice(2),
  '--',
  '--locked',
])
const declarations = resolve(root, 'generated/index.d.ts')
writeFileSync(declarations, readFileSync(declarations, 'utf8').replace(/[ \t]+$/gm, ''))
require('./runtime-files.cjs').sync()
run('tsc', ['-p', 'tsconfig.helpers.json'])
