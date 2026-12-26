#!/usr/bin/env node
/*! Copyright (c) 2016 Tony Kuzub, contributor and maintainer (i@like.audio). Licensed under the Apache License, Version 2.0 (http://www.apache.org/licenses/LICENSE-2.0). Ward-Beck Systems is a trademark (Ward-Beck.com - Ward-Beck.ca). */
/**
 * Runs this module's tests from a clone of this repository alone, and writes test/results/.
 *
 *     node test/run.mjs
 *
 * It fetches the shell (the XTM (Ward-Beck XTM console)) at the commit that module-interface.json names, once, into XTM_SHELL_CACHE
 * (default ~/.cache/xtm-shell), and hands over to its tools/module-standalone.mjs. Needs Node 24, git and Chrome.
 * XTM_SHELL names a checkout of the shell to use in its place. Guide: the XTM's docs/SDK.md, "Test a module".
 */
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { homedir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const module = resolve(dirname(fileURLToPath(import.meta.url)), '..');
const { shell } = JSON.parse(readFileSync(join(module, 'module-interface.json'), 'utf8'));
const checkout = process.env.XTM_SHELL ?? join(process.env.XTM_SHELL_CACHE ?? join(homedir(), '.cache', 'xtm-shell'), shell.commit);
const run = (command, argumentList, directory = checkout) => {
  const { status } = spawnSync(command, argumentList, { cwd: directory, stdio: 'inherit' });
  if (status !== 0) { console.error(`stopped, nothing tested: ${command} ${argumentList.join(' ')}`); process.exit(status ?? 1); }
};
if (!process.env.XTM_SHELL && !existsSync(join(checkout, '.ready'))) {
  mkdirSync(checkout, { recursive: true });
  run('git', ['init', '-q']);
  run('git', ['fetch', '-q', '--depth', '1', shell.repository, shell.commit]);
  run('git', ['checkout', '-q', '--force', 'FETCH_HEAD']);
  run('git', ['submodule', 'update', '-q', '--init', '--recursive', '--depth', '1', '--jobs', '8']);
  run('npm', ['ci', '--no-audit', '--no-fund']);
  writeFileSync(join(checkout, '.ready'), '');
}
process.exit(spawnSync(process.execPath, [join(checkout, 'tools', 'module-standalone.mjs'), '--module', module, ...process.argv.slice(2)], { stdio: 'inherit' }).status ?? 1);
