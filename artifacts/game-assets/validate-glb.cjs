const fs = require('fs');
const path = require('path');
const validator = require(process.env.GEOMETRY_GLTF_VALIDATOR || 'gltf-validator');
(async () => {
 let failures=0;
 for (const file of process.argv.slice(2)) {
  const report=await validator.validateBytes(new Uint8Array(fs.readFileSync(file)),{uri:path.basename(file)});
  fs.writeFileSync(file+'.validation.json',JSON.stringify(report,null,2)+'\n');
  console.log(JSON.stringify({file,errors:report.issues.numErrors,warnings:report.issues.numWarnings,infos:report.issues.numInfos}));
  failures+=report.issues.numErrors;
 }
 process.exitCode=failures?1:0;
})();
