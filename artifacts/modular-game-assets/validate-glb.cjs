// Validate exported glTF and its local external texture resources with Khronos validator.
const fs=require('fs'),path=require('path');
const validator=require(process.env.GEOMETRY_GLTF_VALIDATOR || 'gltf-validator');
(async()=>{let failures=0;for(const file of process.argv.slice(2)){
 const base=path.dirname(path.resolve(file));
 const report=await validator.validateBytes(new Uint8Array(fs.readFileSync(file)),{
  uri:path.basename(file),externalResourceFunction:async uri=>{
   const target=path.resolve(base,decodeURIComponent(uri));
   if(!target.startsWith(base+path.sep))throw new Error('resource escapes artifact directory');
   return new Uint8Array(fs.readFileSync(target));
  }
 });
 fs.writeFileSync(file+'.validation.json',JSON.stringify(report,null,2)+'\n');
 console.log(JSON.stringify({file,errors:report.issues.numErrors,warnings:report.issues.numWarnings,infos:report.issues.numInfos}));failures+=report.issues.numErrors;
}process.exitCode=failures?1:0;})();
