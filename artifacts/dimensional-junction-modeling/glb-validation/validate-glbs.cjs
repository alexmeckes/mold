const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const validatorPath = '/tmp/geometry-gltf-check/node_modules/gltf-validator';
const validator = require(validatorPath);
const [output, ...inputs] = process.argv.slice(2);
if (!output || inputs.length === 0 || fs.existsSync(output)) {
  throw new Error('Supply a fresh report path followed by input workflow directories');
}
const roots = inputs.map(p => path.resolve(p));
function files(root) {
  return fs.readdirSync(root, {withFileTypes: true}).flatMap(entry => {
    const file = path.join(root, entry.name);
    return entry.isDirectory() ? files(file) : entry.isFile() && entry.name.endsWith('.glb') ? [file] : [];
  });
}
(async () => {
  const started = new Date();
  const report = {
    validator_package: validatorPath,
    validator_version: validator.version(),
    node_version: process.version,
    started_utc: started.toISOString(),
    roots,
    files: [],
    skipped_recent_or_changing: [],
  };
  for (const root of roots) {
    for (const file of files(root).sort()) {
      const before = fs.statSync(file);
      if (Date.now() - before.mtimeMs < 2000) {
        report.skipped_recent_or_changing.push(file);
        continue;
      }
      const bytes = fs.readFileSync(file);
      const after = fs.statSync(file);
      if (before.size !== after.size || before.mtimeMs !== after.mtimeMs) {
        report.skipped_recent_or_changing.push(file);
        continue;
      }
      const result = await validator.validateBytes(new Uint8Array(bytes), {uri: path.basename(file)});
      report.files.push({
        file,
        root,
        relative_file: path.relative(root, file),
        bytes: bytes.length,
        sha256: crypto.createHash('sha256').update(bytes).digest('hex'),
        modified_utc: new Date(after.mtimeMs).toISOString(),
        ...result,
      });
    }
  }
  report.finished_utc = new Date().toISOString();
  report.summary = {
    files: report.files.length,
    errors: report.files.reduce((sum, file) => sum + file.issues.numErrors, 0),
    warnings: report.files.reduce((sum, file) => sum + file.issues.numWarnings, 0),
    infos: report.files.reduce((sum, file) => sum + file.issues.numInfos, 0),
    skipped: report.skipped_recent_or_changing.length,
    snapshot_only: true,
  };
  fs.writeFileSync(output, JSON.stringify(report, null, 2) + '\n', {flag: 'wx'});
  console.log(JSON.stringify(report.summary));
  if (report.summary.errors || report.summary.warnings) process.exitCode = 1;
})().catch(error => {console.error(error); process.exitCode = 1;});
