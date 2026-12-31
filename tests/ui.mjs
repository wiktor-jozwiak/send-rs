import {chromium} from 'playwright';
import {spawn} from 'node:child_process';
import assert from 'node:assert/strict';
import {setTimeout as delay} from 'node:timers/promises';
const port=process.env.UI_PORT||18448;
const base='http://127.0.0.1:'+port;
const app=spawn('target/debug/send-server',[],{stdio:'inherit',env:{...process.env,
 PORT:String(port),BASE_URL:base,CUSTOM_TITLE:'Test Send',CUSTOM_LOCALE:'pl',
 SEND_MAIN_NOTICE_HTML:'<strong>Test</strong>',SEND_UPLOAD_AREA_NOTICE_HTML:'Upload',
 SEND_UPLOADS_LIST_NOTICE_HTML:'List',SEND_DOWNLOAD_NOTICE_HTML:'Download',
 SHOW_DELETE_CONFIRM:'true',SHOW_THUNDERBIRD_SPONSOR:'true',
 SEND_FOOTER_DONATE_URL:'https://example.org/donate',SEND_FOOTER_DMCA_URL:'https://example.org/contact',
 CUSTOM_FOOTER_TEXT:'Test footer',UI_COLOR_PRIMARY:'#145da0',MAX_ARCHIVES_PER_USER:'1',
 ARCHIVE_NAME_TEMPLATE:'{filename}-{yyyy}',MAX_FILES_PER_ARCHIVE:'2',
}});
const browser=await chromium.launch();
const page=await browser.newPage({locale:'en-US',viewport:{width:375,height:812},colorScheme:'dark',permissions:['clipboard-read','clipboard-write']});
page.setDefaultTimeout(10000);
page.on('pageerror',console.error);
const file=name=>({name,mimeType:'text/plain',buffer:Buffer.from('testing')});
try{
 for(let i=0;i<60;i++){try{await fetch(base+'/__heartbeat__');break}catch{await delay(100)}}
 await page.addInitScript(()=>Object.defineProperty(navigator,'share',{value:async d=>{window.shared=d}}));
 await page.goto(base);
 await page.waitForSelector('#upload');
 assert.equal(await page.title(),'Test Send');
 assert.equal(await page.getAttribute('html','lang'),'pl');
 assert.equal(await page.textContent('#main-notice strong'),'Test');
 assert.equal(await page.textContent('#credits'),'Test footer');
 assert.equal(await page.locator('#links a').count(),4);
 assert.equal(await page.locator('#sponsor').isVisible(),true);
 assert.equal(await page.evaluate(()=>getComputedStyle(document.documentElement).getPropertyValue('--primary')),'#145da0');
 const manifest=await (await page.request.get(base+'/app.webmanifest')).json();
 assert.equal(manifest.name,'Test Send');
 assert.equal(manifest.lang,'pl');
 await page.evaluate(()=>{
  const data=new DataTransfer();data.setData('text/plain','Hello');
  document.body.dispatchEvent(new ClipboardEvent('paste',{bubbles:true,clipboardData:data}));
 });
 await page.getByText('pasted.txt',{exact:true}).waitFor();
 await page.setInputFiles('#files',[file('second.txt'),file('third.txt')]);
 assert.equal(await page.locator('#selected .item').count(),2);
 assert.match(await page.textContent('#status'),/2/);
 await page.check('#protect');await page.fill('#password','sample');
 await page.click('#eye');assert.equal(await page.getAttribute('#password','type'),'text');
 await page.uncheck('#protect');assert.equal(await page.inputValue('#password'),'');
 await page.selectOption('#limit','2');
 await page.click('#go');await page.waitForSelector('#link');
 const url=await page.inputValue('#link');
 await page.click('#qrbutton');await page.waitForSelector('#modal svg');await page.click('#close');
 await page.click('#native');assert.equal(await page.evaluate(()=>window.shared.url),url);
 await page.click('#copy');assert.equal(await page.evaluate(()=>navigator.clipboard.readText()),url);
 await page.click("#again");
 await page.waitForSelector('#history');
 await page.locator('#items summary').click();
 assert.match(await page.textContent('#items details'),/second.txt/);
 assert.equal(await page.textContent('#list-notice'),'List');
 assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth));
 const name=await page.textContent('#items a');
 assert.match(name,/^pasted-\d{4}\.zip$/);
 // Migrate old single-upload localStorage, keeping the owner's permissions.
 await page.evaluate(()=>{
   const [entry]=JSON.parse(localStorage['send:history']);
   localStorage.setItem(entry.id,JSON.stringify(entry));localStorage.removeItem('send:history');
 });
 await page.reload();await page.waitForSelector('#items a');
 assert.equal(await page.getAttribute('#items a','href'),url);
 await page.setInputFiles('#files',file('max.txt'));await page.click('#go');
 await page.waitForFunction(()=>document.querySelector('#status').textContent.includes('jedno archiwum'));
 await page.goto(url);
 await page.waitForSelector('#go');
 assert.equal(await page.textContent('#download-notice'),'Download');
 await page.goto(base);await page.waitForSelector('#items article');
 page.once('dialog',d=>d.dismiss());
 await page.click('[data-action=delete]');assert(await page.isVisible('#history'));
 page.once('dialog',d=>d.accept());
 await page.click('[data-action=delete]');await page.waitForSelector('#history',{state:'hidden'});
 await page.goto(url);await page.waitForSelector('#finish');
 assert.match(await page.textContent('#title'),/wygasł/);
 await page.goto(base+'/unsupported/outdated');await page.waitForSelector('#finish');
 assert.match(await page.textContent('#result-text'),/Firefoksa/);
 console.log('PASS mobile dark layout, branded UI, Fluent, paste, limits, password preview, copy, QR, Web Share, history migration, delete and error pages');
} catch(error){console.error(await page.locator('body').innerText());throw error}
finally{await browser.close();app.kill()}
