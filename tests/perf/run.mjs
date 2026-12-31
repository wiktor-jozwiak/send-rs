import {chromium} from 'playwright';
import {spawn,execFileSync} from 'node:child_process';
import {createInterface} from 'node:readline';
import {setTimeout as wait} from 'node:timers/promises';
import {createHash,randomBytes} from 'node:crypto';
import {createReadStream,writeFileSync,mkdtempSync,rmSync,appendFileSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import assert from 'node:assert/strict';
import http from 'node:http';
const {OUT,RUN,PORT}=process.env;
assert(/^sendperf-\d+$/.test(RUN));
const base='http://127.0.0.1:'+PORT;
const sampler=spawn('python3',['tests/perf/sample.py'],{stdio:['pipe','pipe','inherit']});
const ack=createInterface({input:sampler.stdout})[Symbol.asyncIterator]();
const tag=async s=>{sampler.stdin.write(s+'\n');assert.equal((await ack.next()).value,'ok')};
const dir=mkdtempSync(join(tmpdir(),'send-rs-'));
const now=()=>performance.now();
const results={node:process.version,phases:[]};
const save=()=>writeFileSync(OUT+'/results.json',JSON.stringify(results,null,2));
async function phase(name,fn){
 await tag('start '+name);
 const start=now(),value=await fn(),ms=now()-start;
 await tag('end '+name);
 results.phases.push({name,ms,...value});save();
 console.log(name,Math.round(ms)+'ms',value?.rps||'');
 return value;
}
const idle=(name,ms)=>phase(name,async()=>{await wait(ms)});
async function api(path,c){
 const agent=new http.Agent({keepAlive:true,maxSockets:c});
 const samples=[];let errors=0;
 const get=()=>new Promise(resolve=>{
   const t=now();
   http.get(base+path,{agent,timeout:5000},res=>{
     res.resume();res.on('end',()=>{if(res.statusCode!==200)errors++;resolve(now()-t)});
   }).on('timeout',function(){this.destroy()}).on('error',()=>{errors++;resolve(now()-t)});
 });
 await Promise.all(Array.from({length:c},get));
 await phase(path+'@'+c,async()=>{
  const t=now();
  await Promise.all(Array.from({length:c},async()=>{while(now()-t<3500)samples.push(await get())}));
  const rps=samples.length*1000/(now()-t);
  samples.sort((a,b)=>a-b);
  const pct=p=>samples[Math.ceil(p*samples.length)-1];
  return {rps,n:samples.length,errors,p50:pct(.5),p95:pct(.95),p99:pct(.99)};
 });
 agent.destroy();
}
async function hash(path){
 const h=createHash('sha256');for await(const chunk of createReadStream(path))h.update(chunk);
 return h.digest('hex');
}
let browser;
async function page(block=false){
 const p=await browser.newPage({locale:'pl-PL',acceptDownloads:true,serviceWorkers:block?'block':'allow'});
 p.setDefaultTimeout(180000);
 return p;
}
async function trial(size,count,round,mode='stream'){
 const label=[mode,size,count,round].join('-');
 const file=join(dir,'input.bin');
 writeFileSync(file,Buffer.alloc(0));
 for(let k=0;k<size;k++)appendFileSync(file,randomBytes(1048576));
 const expected=await hash(file);
 const clients=await Promise.all(Array.from({length:count},async()=>{
  const p=await page(mode==='blob');
  await p.goto(base); await p.waitForSelector('#pick');
  await p.setInputFiles('#files',file);
  if(mode==='password'){await p.check('#protect');await p.fill('#password','test123');}
  await p.waitForSelector('#go:enabled');
  return p;
 }));
 const up=await phase('up-'+label,async()=>{
   const times=await Promise.all(clients.map(async p=>{
     const t=now();await p.evaluate(()=>document.querySelector('#go').click());
     await p.waitForFunction(()=>document.querySelector('#link')?.value.includes('/download/'));
     return now()-t;
   }));
   return {size,count,times};
 });
 if(round===1){
   up.storedBytes=Number(execFileSync('docker',['exec',RUN+'-app','sh','-c','wc -c /app/data/* | tail -1']).toString().trim().split(/\s/)[0]);
   up.valkeyBytes=Number(execFileSync('docker',['exec',RUN+'-db','valkey-cli','info','memory']).toString().match(/used_memory:(\d+)/)[1]);
   Object.assign(results.phases.at(-1),up);
 }
 await Promise.all(clients.map(async p=>{
   await p.goto(await p.inputValue('#link'));
   if(mode==='password'){await p.fill('#password','test123');await p.click('#security button');}
   await p.waitForSelector('#go:enabled');
 }));
 const files=[];
 await phase('down-'+label,async()=>{
   const times=await Promise.all(clients.map(async p=>{
     const pending=p.waitForEvent('download');
     const t=now();await p.evaluate(()=>document.querySelector('#go').click());
     const d=await pending;await d.path();files.push(d);
     return now()-t;
   }));
   return {size,count,times};
 });
 for(const d of files){
  assert.equal(d.url().includes('/_save/'),mode!=='blob');
  assert.equal(await hash(await d.path()),expected);await d.delete();
 }
 await Promise.all(clients.map(p=>p.context().close()));
 results.verified=(results.verified||0)+count;save();
}
try{
 await idle('idle',10000);
 for(const path of ['/config','/__heartbeat__','/'])for(const c of [1,8,32])await api(path,c);
 browser=await chromium.launch();
 results.chromium=browser.version();
 const cold=[],warm=[];
 for(let i=0;i<15;i++){
   const p=await page();
   for(const a of [cold,warm]){
    const t=now();await p.goto(base,{waitUntil:'commit'});
    await p.waitForFunction(()=>document.querySelector('#pick')?.innerText && document.querySelector('#files').offsetWidth);
    a.push(now()-t);
    await p.waitForLoadState('networkidle');
    if(i===0){
      results[a===cold?'coldResources':'warmResources']=await p.evaluate(()=>[...performance.getEntriesByType('navigation'),...performance.getEntriesByType('resource')].map(e=>[new URL(e.name).pathname,e.transferSize,e.encodedBodySize]));
    }
   }
   if(!i)await idle('page',5000);
   await p.context().close();
 }
 Object.assign(results,{cold,warm});save();
 await trial(1,1,0);
 for(const [size,count,n,mode] of [[1,1,5],[32,1,5],[32,4,3],[32,8,3],[32,1,2,'password'],[32,1,2,'blob'],[256,1,2],[1024,1,1]]){
   for(let i=1;i<=n;i++)await trial(size,count,i,mode);
 }
 await browser.close();browser=null;
 await idle('after',12000);
}finally{
 await browser?.close();sampler.stdin.end();rmSync(dir,{recursive:true,force:true});
}
