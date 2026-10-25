const fs = require('node:fs');
const path = require('node:path');
const crypto = require('node:crypto');
const validator = require('gltf-validator');
const [root, output] = process.argv.slice(2);
if (!root || !output || fs.existsSync(output)) throw new Error('Supply input directory and new report path');
function files(dir) {
  return fs.readdirSync(dir, {withFileTypes:true}).flatMap(e =>
    e.isDirectory() ? files(path.join(dir,e.name)) : e.name.endsWith('.glb') ? [path.join(dir,e.name)] : []);
}
(async () => {
  const reports = [];
  for (const file of files(root).sort()) {
    const bytes = fs.readFileSync(file);
    const result = await validator.validateBytes(new Uint8Array(bytes), {uri:path.basename(file)});
    reports.push({file:path.relative(root,file), sha256:crypto.createHash('sha256').update(bytes).digest('hex'), validator:validator.version(), ...result});
  }
  if (!reports.length) throw new Error('No GLBs found');
  fs.writeFileSync(output,JSON.stringify(reports,null,2)+'\n');
  const errors=reports.reduce((n,r)=>n+r.issues.numErrors,0);
  const warnings=reports.reduce((n,r)=>n+r.issues.numWarnings,0);
  console.log(JSON.stringify({files:reports.length,errors,warnings}));
  if (errors || warnings) process.exitCode=1;
})().catch(e=>{console.error(e);process.exitCode=1});
