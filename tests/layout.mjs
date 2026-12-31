// Run against a local Send RS instance with the default Compose configuration.
import {chromium} from 'playwright';
import assert from 'node:assert/strict';

const base = process.env.BASE_URL || 'http://localhost:1444';
const browser = await chromium.launch();
try {
  for (const [width,height,colorScheme] of [
    [1904,989,'dark'], [1100,690,'light'], [800,650,'dark'],
    [375,812,'dark'], [320,660,'light']
  ]) {
    const page = await browser.newPage({locale:'pl-PL',viewport:{width,height},colorScheme});
    await page.goto(base);
    await page.waitForSelector('#pick');
    assert.equal(await page.textContent('#pick'),'Wybierz pliki do wysłania');
    assert.match(await page.textContent('#hint'),/1 GB/);
    const drop = await page.locator('#drop').boundingBox();
    const intro = await page.locator('#intro').boundingBox();
    assert(width < 768 ? intro.y >= drop.y + drop.height : intro.x >= drop.x + drop.width);
    const chooser = page.waitForEvent('filechooser');
    await page.click('#drop');
    await (await chooser).setFiles(['a.txt','b.txt'].map(name=>({
      name,mimeType:'text/plain',buffer:Buffer.alloc(1024)
    })));
    assert.deepEqual(await page.locator('#selected span').allTextContents(),['b.txt','a.txt']);
    assert.equal(await page.inputValue('#limit'),'1');
    assert.equal(await page.inputValue('#time'),'86400');
    assert.deepEqual(await page.locator('#time option').evaluateAll(opts=>opts.map(o=>+o.value)),
      [3600,86400,604800,2592000]);
    await page.check('#protect');
    assert(await page.isVisible('#password'));
    assert(await page.evaluate(()=>document.documentElement.scrollWidth <= innerWidth));
    await page.locator('#selected button').first().click();
    assert.deepEqual(await page.locator('#selected span').allTextContents(),['a.txt']);
    await page.locator('#selected button').click();
    assert(await page.isVisible('#drag'));
    assert(await page.isHidden('#go'));
    await page.close();
    console.log('PASS',width,height,colorScheme);
  }
} finally {
  await browser.close();
}
