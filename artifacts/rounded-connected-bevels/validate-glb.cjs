#!/usr/bin/env node
// Set NODE_PATH to an installation of gltf-validator@2.0.0-dev.3.10.
const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const validator = require('gltf-validator');
(async () => {
  let failures = 0;
  if (process.argv.length < 3) throw new Error('Provide at least one GLB path');
  for (const file of process.argv.slice(2)) {
    const output = file + '.validation.json';
    if (fs.existsSync(output)) throw new Error('Validation evidence already exists: ' + output);
    const bytes = fs.readFileSync(file);
    const report = await validator.validateBytes(new Uint8Array(bytes), {uri: path.basename(file)});
    fs.writeFileSync(output, JSON.stringify(report, null, 2) + '\n', {flag: 'wx'});
    console.log(JSON.stringify({file, validator: validator.version(), sha256: crypto.createHash('sha256').update(bytes).digest('hex'), errors: report.issues.numErrors, warnings: report.issues.numWarnings, infos: report.issues.numInfos}));
    failures += report.issues.numErrors + report.issues.numWarnings;
  }
  process.exitCode = failures ? 1 : 0;
})().catch(error => { console.error(error.stack); process.exitCode = 1; });
