const fs = require('fs');
const path = require('path');
const crypto = require('crypto');
const validator = require('/tmp/geometry-gltf-check/node_modules/gltf-validator');
(async () => {
  const root = path.resolve(process.argv[2]);
  const output = path.resolve(process.argv[3]);
  function files(dir) {
    return fs.readdirSync(dir, {withFileTypes:true}).flatMap(entry => {
      const name=path.join(dir,entry.name);
      return entry.isDirectory()? files(name) : entry.name.endsWith('.glb')? [name]:[];
    });
  }
  const reports=[];
  for (const file of files(root).sort()) {
    const bytes=fs.readFileSync(file);
    const result=await validator.validateBytes(new Uint8Array(bytes),{uri:path.relative(root,file)});
    reports.push({file:path.relative(root,file),sha256:crypto.createHash('sha256').update(bytes).digest('hex'),validator:result.validatorVersion,issues:result.issues});
  }
  if (!reports.length) throw Error('No GLBs present');
  const summary={input_root:root,validator_package:'/tmp/geometry-gltf-check/node_modules/gltf-validator',files:reports.length,errors:reports.reduce((n,r)=>n+r.issues.numErrors,0),warnings:reports.reduce((n,r)=>n+r.issues.numWarnings,0),reports};
  fs.writeFileSync(output,JSON.stringify(summary,null,2)+'\n');
  console.log(JSON.stringify({files:summary.files,errors:summary.errors,warnings:summary.warnings,output}));
  if(summary.errors||summary.warnings)process.exitCode=1;
})().catch(error=>{console.error(error);process.exitCode=1;});
