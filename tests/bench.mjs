// Run only against an isolated, anonymous local instance with one download per link.
import {chromium} from 'playwright';
import assert from 'node:assert/strict';
import {randomBytes} from 'node:crypto';
import {mkdtemp,readFile,rm,writeFile} from 'node:fs/promises';
import {tmpdir} from 'node:os';
import {join} from 'node:path';

const base = process.env.BASE_URL || 'http://localhost:1444';
assert.match(base, /^http:\/\/(localhost|127\.0\.0\.1):\d+$/);
const now = () => performance.now();
function stats(times) {
  const sorted = [...times].sort((a,b)=>a-b);
  const pct = x => sorted[Math.ceil(sorted.length*x)-1];
  return {n: sorted.length, medianMs:pct(.5), p95Ms:pct(.95), minMs:sorted[0], maxMs:sorted.at(-1)};
}
const result = {base, config:[], transfers:[]};
async function config() {
  const start = now();
  const response = await fetch(base+'/config');
  assert(response.ok);
  const body = await response.json();
  assert.equal(body.DEFAULTS.DOWNLOADS,1);
  return now()-start;
}
for(const clients of [1,8]) {
  const times=[];
  await Promise.all(Array.from({length:clients},config));
  const start = now();
  await Promise.all(Array.from({length:clients},async()=>{
    for(let i=0;i<1000/clients;i++) times.push(await config());
  }));
  result.config.push({clients,requestsPerSec:times.length*1000/(now()-start),...stats(times)});
}
const browser = await chromium.launch();
const dir = await mkdtemp(join(tmpdir(),'send-bench-'));
try {
  result.chromium=browser.version();
  const times=[];
  for(let i=0;i<15;i++) {
    const page=await browser.newPage({locale:'pl-PL'});
    const start=now();
    await page.goto(base,{waitUntil:'commit'});
    await page.waitForFunction(()=>document.querySelector('#pick')?.innerText && document.querySelector('#files').offsetWidth);
    times.push(now()-start);
    await page.context().close();
  }
  result.freshContext={...stats(times),times};
  const page=await browser.newPage({acceptDownloads:true});
  for(const MiB of [1,32]) {
    const input=join(dir,'benchmark.bin');
    const data=randomBytes(MiB*1024*1024);
    await writeFile(input,data);
    const up=[],down=[];
    for(let i=0;i<8;i++) {
      await page.goto(base);
      await page.waitForSelector('#upload');
      await page.setInputFiles('#files',input);
      await page.waitForSelector('#go:enabled');
      let start=now();
      await page.evaluate(()=>document.querySelector('#go').click());
      await page.waitForFunction(()=>document.querySelector('#link')?.value.includes('/download/'));
      const upload=now()-start;
      const link=await page.inputValue('#link');
      await page.goto(link);
      await page.waitForSelector('#go:enabled');
      const pending=page.waitForEvent('download');
      start=now();
      await page.evaluate(()=>document.querySelector('#go').click());
      const file=await pending;
      const path=await file.path();
      const download=now()-start;
      assert(file.url().includes('/_save/'));
      assert(data.equals(await readFile(path)));
      await file.delete();
      if(i) {up.push(upload);down.push(download);}
    }
    const summary=times=>({...stats(times),medianMiBps:1000*MiB/stats(times).medianMs,times});
    result.transfers.push({MiB,upload:summary(up),download:summary(down)});
  }
  console.log(JSON.stringify(result,null,2));
} finally {
  await browser.close();
  await rm(dir,{recursive:true,force:true});
}
