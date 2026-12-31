import { chromium } from 'playwright';
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import { execFileSync } from 'node:child_process';
const base=process.env.BASE_URL||'http://localhost:1443';
const browser=await chromium.launch();
const page=await browser.newPage({acceptDownloads:true,serviceWorkers:process.env.NO_STREAMS?"block":"allow"});
page.setDefaultTimeout(30000);
page.on('pageerror',console.error);
page.on('console',m=>{if(m.type()==='error')console.log(m.text())});
const data=Buffer.alloc(9500000,65);
try {
for(const multiple of [false,true]){
 await page.goto(base);
 await page.waitForSelector('#upload');
 const files=[{name:'hello.bin',mimeType:'application/octet-stream',buffer:data}];
 if(multiple)files.push({name:'one.txt',mimeType:'text/plain',buffer:Buffer.from('test')});
 await page.setInputFiles('#files',files);
 if(multiple){await page.check('#protect');await page.fill('#password','żółty');}
 await page.click('#go');
 await page.waitForSelector('#link');
 const url=await page.inputValue('#link');
 assert(url.startsWith(base+'/download/'));
 await page.goto(url);
 if(multiple){
 await page.fill('#password','bad');
 await page.click('#security button');
 await page.waitForFunction(()=>document.querySelector('#status').textContent.length>2);
 await page.fill('#password','żółty');
 await page.click('#security button');
 }
 const [download]=await Promise.all([page.waitForEvent('download'),page.click('#go')]);
 const path=await download.path();
 if(multiple){
 assert.deepEqual(execFileSync('unzip',['-p',path,'hello.bin'],{maxBuffer:11000000}),data);
 assert.equal(execFileSync('unzip',['-p',path,'one.txt']).toString(),'test');
 }else assert.deepEqual(await fs.readFile(path),data);
 assert.equal((await page.request.get(url.split('#')[0])).status(),404);
 assert.equal(download.url().includes("/_save/"),!process.env.NO_STREAMS);
 console.log("PASS",download.suggestedFilename(),process.env.NO_STREAMS?"Blob":"worker");
}
await page.goto(base);
await page.waitForSelector('#upload');
await page.setInputFiles('#files',{name:'history.txt',mimeType:'text/plain',buffer:data});
await page.click('#go');await page.waitForSelector('#link');
const url=await page.inputValue('#link');
await page.click('#again');await page.waitForSelector('.item select');
await Promise.all([page.waitForResponse(r=>r.url().includes('/api/params/')&&r.ok()),page.selectOption('.item select','2')]);
await page.reload();await page.waitForSelector('.item select');assert.equal(await page.inputValue('.item select'),'2');
await page.click('#items button');await page.waitForSelector('#history',{state:'hidden'});
assert.equal((await page.request.get(url.split('#')[0])).status(),404);
console.log('PASS history');
} catch(e){console.log(await page.locator('body').innerText());throw e} finally{await browser.close()}
