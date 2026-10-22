// Validate supplied GLBs with an explicitly supplied installed glTF Validator module.
const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const validator = require(path.resolve(process.argv[2]));
(async () => {
  for (const filename of process.argv.slice(3)) {
    const output = filename + '.validation.json';
    if (fs.existsSync(output)) throw new Error('Refusing existing report: ' + output);
    const data = fs.readFileSync(filename);
    const report = await validator.validateBytes(new Uint8Array(data), { uri: path.basename(filename) });
    report.input_sha256 = crypto.createHash('sha256').update(data).digest('hex');
    fs.writeFileSync(output, JSON.stringify(report, null, 2) + '\n', { flag: 'wx' });
    console.log(filename, report.issues);
    if (report.issues.numErrors || report.issues.numWarnings) process.exitCode = 1;
  }
})().catch(error => { console.error(error); process.exitCode = 1; });
