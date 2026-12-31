// End-to-end interoperability test: FxA is local, JWE is produced independently by Node.
import {chromium} from 'playwright';
import {createServer} from 'node:http';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {createHash,createCipheriv,createDecipheriv,randomBytes,createPublicKey,
  diffieHellman,generateKeyPairSync,hkdfSync} from 'node:crypto';
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';

const hash=b=>createHash('sha256').update(b).digest();
const b64=b=>Buffer.from(b).toString('base64url');
const json=o=>b64(JSON.stringify(o));
const scope='https://identity.mozilla.com/apps/send';
const secret=randomBytes(32);
const key=Buffer.from(hkdfSync('sha256',secret,'','fileList',16));
const kid=b64(hash(key)).slice(0,16);
const port=process.env.SYNC_PORT||18447;
const base='http://127.0.0.1:'+port;
const requests=new Map();
let revocations=0,refreshes=0;
function bundle(jwk){
 const {publicKey,privateKey}=generateKeyPairSync('ec',{namedCurve:'prime256v1'});
 const shared=diffieHellman({privateKey,publicKey:createPublicKey({key:jwk,format:'jwk'})});
 const header=json({epk:publicKey.export({format:'jwk'}),alg:'ECDH-ES',enc:'A256GCM'});
 const kek=hash(Buffer.concat([Buffer.from('00000001','hex'),shared,
    Buffer.from('00000007','hex'),Buffer.from('A256GCM'),Buffer.from('000000000000000000000100','hex')]));
 const iv=randomBytes(12);
 const aes=createCipheriv('aes-256-gcm',kek,iv);
 aes.setAAD(Buffer.from(header));
 const data=Buffer.concat([aes.update(JSON.stringify({[scope]:{k:b64(secret)}})),aes.final()]);
 return [header,'',b64(iv),b64(data),b64(aes.getAuthTag())].join('.');
}
function openList(bytes){
 assert.equal(bytes.readUInt32BE(16),65536);
 const derive=(label,len)=>Buffer.from(hkdfSync('sha256',key,bytes.subarray(0,16),'Content-Encoding: '+label+'\0',len));
 const aes=createDecipheriv('aes-128-gcm',derive('aes128gcm',16),derive('nonce',12));
 aes.setAuthTag(bytes.subarray(-16));
 const data=Buffer.concat([aes.update(bytes.subarray(21,-16)),aes.final()]);
 assert.equal(data.at(-1),2);
 return JSON.parse(data.subarray(0,-1).toString());
}
const provider=createServer(async(req,res)=>{
 const url=new URL(req.url,origin);
 let body='';for await(const chunk of req)body+=chunk;
 const data=body?JSON.parse(body):{};
 res.setHeader('content-type','application/json');
 const reply=o=>res.end(JSON.stringify(o));
 switch(url.pathname){
 case '/.well-known/openid-configuration':return reply({authorization_endpoint:origin+'/authorize',token_endpoint:origin+'/token',jwks_uri:origin+'/jwks',userinfo_endpoint:origin+'/profile',revocation_endpoint:origin+'/revoke'});
 case '/authorize':{
  const args=Object.fromEntries(url.searchParams);
  assert.equal(args.access_type,'offline');
  assert.equal(args.email,'demo@example.org');
  const code=b64(randomBytes(16));requests.set(code,args);
  res.writeHead(302,{Location:args.redirect_uri+'?state='+args.state+'&code='+code});return res.end();
 }
 case '/token':{
  if(data.grant_type==='refresh_token'){
   refreshes++;assert(data.refresh_token.startsWith('refresh-'));
   return reply({access_token:'access-refreshed',refresh_token:'refresh-rotated',expires_in:3600});
  }
  const args=requests.get(data.code);
  assert.equal(b64(hash(data.code_verifier)),args.code_challenge);
  return reply({access_token:'access',refresh_token:'refresh-original',expires_in:3,
    keys_jwe:bundle(JSON.parse(Buffer.from(args.keys_jwk,'base64url')))});
 }
 case '/profile':return reply({displayName:'Test User',email:'demo@example.org'});
 case '/verify':return reply({user:'alice',scope:[scope]});
 case '/revoke':revocations++;return reply({});
 default:res.writeHead(404);res.end();
 }
});
provider.listen(0,'127.0.0.1');await once(provider,'listening');
const origin='http://127.0.0.1:'+provider.address().port;
const app=spawn('target/debug/send-server',[],{stdio:'inherit',env:{...process.env,PORT:String(port),BASE_URL:base,FXA_URL:origin,FXA_CLIENT_ID:'test',FXA_REQUIRED:'true'}});
const browser=await chromium.launch();
const pages=[];
async function device(){
 const page=await browser.newPage({locale:'en-US'});
 pages.push(page);page.setDefaultTimeout(7500);
 page.on('pageerror',console.error);
 await page.goto(base);
 await page.fill('#email','demo@example.org');await page.click('#signin');
 await page.waitForSelector('#upload');
 assert.equal(await page.textContent('#username'),'Test User');
 return page;
}
async function upload(page,name){
 await page.setInputFiles('#files',{name,mimeType:'text/plain',buffer:Buffer.from('hello')});
 await page.selectOption('#limit','3');
 await page.click('#go');await page.waitForSelector('#link');
 await page.locator('#share-name').filter({hasText:name}).waitFor();
 await page.waitForFunction(name=>Array.from(document.querySelectorAll('#items a')).some(a=>a.textContent===name),name);
}
try{
 for(let i=0;i<60;i++){try{await fetch(base+'/__heartbeat__');break}catch{await delay(100)}}
 const a=await device();
 await upload(a,'one.txt');
 const url=await a.inputValue('#link');
 await a.click('#again');await a.waitForSelector('#sync');
 const endpoint=base+'/api/filelist/'+kid;
 const res=await a.request.get(endpoint);
 assert.equal(res.status(),200);
 const encrypted=await res.body();
 assert(!encrypted.includes('one.txt'));assert(!encrypted.includes(url));
 assert.equal(openList(encrypted)[0].url,url);
 // Re-seal the entry independently, as an existing Send v3 client would.
 const oldList=openList(encrypted);
 const salt=randomBytes(16);
 const derive=(label,len)=>Buffer.from(hkdfSync('sha256',key,salt,'Content-Encoding: '+label+'\0',len));
 const aes=createCipheriv('aes-128-gcm',derive('aes128gcm',16),derive('nonce',12));
 const legacy=Buffer.concat([salt,Buffer.from([0,1,0,0,0]),aes.update(JSON.stringify(oldList)+'\x02'),aes.final(),aes.getAuthTag()]);
 assert.equal((await a.request.post(endpoint,{data:legacy})).status(),200);
 const b=await device();
 await b.waitForSelector('#items a');
 assert.equal(await b.getAttribute('#items a','href'),url);
 await b.selectOption('#items select','4');
 await b.waitForFunction(()=>document.querySelector('.expiry')?.textContent.includes('4 download'));
 await a.click('#sync');
 await a.waitForFunction(()=>document.querySelector('#items select')?.value==='4');
 const conflict=await a.request.post(endpoint,{headers:{'if-match':res.headers().etag},data:encrypted});
 assert.equal(conflict.status(),412);
 const recipient=await browser.newPage();
 await recipient.goto(url);
 const [download]=await Promise.all([recipient.waitForEvent('download'),recipient.click('#go')]);
 assert.equal(await download.failure(),null);
 await recipient.close();
 await b.click('#sync');
 await b.waitForFunction(()=>document.querySelector('.expiry')?.textContent.includes('3 download'));
 assert.equal(openList(await (await b.request.get(endpoint)).body())[0].dtotal,1);
 await a.reload();
 await Promise.all([upload(a,'left.txt'),upload(b,'right.txt')]);
 await Promise.all([a,b].map(p=>p.click('#again')));
 await delay(3100);
 await Promise.all([a,b].map(async p=>{
  await p.click('#sync');await p.waitForFunction(()=>document.querySelectorAll('#items article').length===3);
  assert.equal(await p.textContent('#sync-status'),'');
 }));
 assert(refreshes>=2);
 await b.locator('#items article').filter({hasText:'one.txt'}).locator('[data-action=delete]').click();
 await b.waitForFunction(()=>document.querySelectorAll('#items article').length===2);
 await a.click('#sync');await a.waitForFunction(()=>document.querySelectorAll('#items article').length===2);
 assert.equal(openList(await (await a.request.get(endpoint)).body()).length,2);
 // A missing authentication tag must never make this client replace remote data.
 const saved=await (await a.request.get(endpoint)).body();
 const truncated=saved.subarray(0,-16);
 assert.equal((await a.request.post(endpoint,{data:truncated})).status(),200);
 await a.click('#sync');
 await a.waitForFunction(()=>document.querySelector('#sync-status').textContent.includes('Sync failed'));
 assert.deepEqual(await (await a.request.get(endpoint)).body(),truncated);
 assert.equal(await a.locator('#items article').count(),2);
 assert.equal((await a.request.post(endpoint,{data:saved})).status(),200);
 await a.click('#sync');
 await a.waitForFunction(()=>!document.querySelector('#sync-status').textContent);
 for(const p of [a,b]){
  await p.click('#account summary');await p.click('#logout');await p.waitForSelector('#signup');
  assert.equal(await p.evaluate(()=>Object.keys(localStorage).some(k=>k.startsWith('send:history')||k==='send:list-key')),false);
  assert.equal((await p.request.get(endpoint)).status(),401);
 }
 assert.equal(revocations,4);
 console.log('PASS FxA JWE, independent ECE decryption, two browsers, concurrent uploads, limits, deletion, refresh, revocation and cleanup');
} catch(e){for(const p of pages)console.error(await p.locator('body').innerText());throw e}
finally{await browser.close();app.kill();provider.close()}
