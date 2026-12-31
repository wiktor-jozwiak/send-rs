import {createHmac,randomBytes} from 'node:crypto';
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
const base=process.env.BASE_URL||'http://localhost:1443';
const key=randomBytes(64);
const auth='send-v1 '+key.toString('base64url');
const r=await fetch(base+'/api/upload',{method:'POST',headers:{Authorization:auth,'X-File-Metadata':'TEST'},body:Buffer.alloc(24*1024*1024)});
assert.equal(r.status,200);
const {id,owner}=await r.json();
async function download(){
 const response=await fetch(base+'/api/exists/'+id);
 assert.equal(response.status,200);
 const nonce=Buffer.from(response.headers.get('www-authenticate').split(' ')[1],'base64');
 const signature=createHmac('sha256',key).update(nonce).digest('base64url');
 return fetch(base+'/api/download/'+id,{headers:{Authorization:'send-v1 '+signature}});
}
try{
 const first=await download();assert.equal(first.status,200);
 const reader=first.body.getReader();
 await reader.read();await reader.cancel();await delay(400);
 const second=await download();assert.equal(second.status,200);
 assert.equal((await second.arrayBuffer()).byteLength,24*1024*1024);
 assert.equal((await fetch(base+'/api/exists/'+id)).status,404);
 console.log('PASS interrupted download releases reservation, completed download consumes it');
}finally{
 await fetch(base+'/api/delete/'+id,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({owner_token:owner})});
}
