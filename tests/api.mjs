// Independent Send v3 client implemented with the original Web Crypto parameters.
import assert from 'node:assert/strict';
import { once } from 'node:events';
import { setTimeout as sleep } from 'node:timers/promises';
const base=process.env.BASE_URL||'http://localhost:1443';
const request=(path,params)=>fetch(base+path,params);
const {subtle}=crypto;
const b64=data=>Buffer.from(data).toString('base64url');
const secret=crypto.getRandomValues(new Uint8Array(16));
const hkdf=await subtle.importKey('raw',secret,'HKDF',false,['deriveKey']);
const derive=(info,algorithm,ops,salt=new Uint8Array())=>subtle.deriveKey(
 {name:'HKDF',hash:'SHA-256',salt,info:Buffer.from(info)},hkdf,algorithm,true,ops);
const auth=await derive('authentication',{name:'HMAC',hash:'SHA-256'},['sign']);
const authorization='send-v1 '+b64(await subtle.exportKey('raw',auth));
const aes={name:'AES-GCM',length:128};
const metaKey=await derive('metadata',aes,['encrypt']);
const fileMetadata=b64(await subtle.encrypt({name:'AES-GCM',iv:new Uint8Array(12)},metaKey,Buffer.from(JSON.stringify({name:'webcrypto.txt',size:4,type:'text/plain'}))));
const salt=crypto.getRandomValues(new Uint8Array(16));
const dataKey=await derive('Content-Encoding: aes128gcm\0',aes,['encrypt'],salt);
const nonceKey=await derive('Content-Encoding: nonce\0',aes,['encrypt'],salt);
const iv=(await subtle.exportKey('raw',nonceKey)).slice(0,12);
const body=Buffer.concat([salt,Buffer.from([0,1,0,0,0]),Buffer.from(await subtle.encrypt({name:'AES-GCM',iv},dataKey,Buffer.from('test\x02')))]);
const challenge=r=>Buffer.from(r.headers.get('www-authenticate').split(' ')[1],'base64');
const sign=async r=>({headers:{Authorization:'send-v1 '+b64(await subtle.sign('HMAC',auth,challenge(r)))}});
assert.equal((await request('/__heartbeat__')).status,200);
const upload=await request('/api/upload',{method:'POST',headers:{authorization,'X-File-Metadata':fileMetadata},body});
assert.equal(upload.status,200);
const {id,owner,url}=await upload.json();
const post=(action,params)=>request('/api/'+action+'/'+id,{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({owner_token:owner,...params})});
assert.equal((await post('delete',{owner_token:'bad'})).status,401);
assert.equal((await post('params',{dlimit:0})).status,400);
assert.equal((await post('params',{dlimit:2})).status,200);
const headers=await sign(upload);
const meta=await request('/api/metadata/'+id,headers);
const obj=await meta.json();
assert.equal(obj.metadata,fileMetadata);assert.equal(obj.finalDownload,false);assert(obj.ttl>0);
assert.equal((await request('/api/metadata/'+id,headers)).status,401);
const opts=await sign(meta);
const responses=await Promise.all(Array.from({length:8},()=>request('/api/download/blob/'+id,opts)));
assert.equal(responses.filter(r=>r.ok).length,1);
assert.deepEqual(Buffer.from(await responses.find(r=>r.ok).arrayBuffer()),body);
assert.equal((await (await post('info',{})).json()).dtotal,1);
const last=await sign(responses.find(r=>r.ok));
const attempts=await Promise.all(Array.from({length:8},()=>request('/api/download/'+id,last)));
assert.equal(attempts.filter(r=>r.ok).length,1);
assert.equal((await request('/api/exists/'+id)).status,404);
console.log('PASS HTTP, authorization, replay, concurrent download limits');
async function open(timeLimit){
 const ws=new WebSocket(base.replace('http','ws')+'/api/ws');
 await once(ws,'open');
 ws.send(JSON.stringify({fileMetadata,authorization,timeLimit,dlimit:1}));
 return [ws,JSON.parse((await once(ws,'message'))[0].data)];
}
const [invalid,error]=await open(-1);assert.equal(error.error,400);invalid.close();
const [cancel,aborted]=await open(30);cancel.send(body);cancel.close();await once(cancel,'close');
assert.equal((await request('/api/exists/'+aborted.id)).status,404);
const [ws,short]=await open(1);ws.send(body);ws.send(new Uint8Array([0]));
assert.equal(JSON.parse((await once(ws,'message'))[0].data).ok,true);
assert.equal((await request('/api/exists/'+short.id)).status,200);
await sleep(1150);
assert.equal((await request('/api/exists/'+short.id)).status,404);
console.log('PASS WebSocket, invalid time, cancellation, expiration');
if(process.env.BROWSER){
 const {chromium}=await import('playwright');
 const [sock,transfer]=await open(60);sock.send(body);sock.send(new Uint8Array([0]));
 await once(sock,'message');
 const browser=await chromium.launch();
 try{
 const page=await browser.newPage();await page.goto(transfer.url+'#'+b64(secret));
 const [download]=await Promise.all([page.waitForEvent('download'),page.click('#go')]);
 const fs=await import('node:fs/promises');
 assert.equal(await fs.readFile(await download.path(),'utf8'),'test');
 console.log('PASS Web Crypto → Rust/WASM');
 }finally{await browser.close()}
}
