import init from '/pkg/send_web.js';

// Browser API adapter. The Rust client decrypts records and writes the ZIP.
const ready = (async () => {
  if (!('serviceWorker' in navigator) || !globalThis.TransformStream) return false;
  try {
    const test = new ReadableStream();
    structuredClone(test, {transfer:[test]}).cancel();
    await navigator.serviceWorker.register('/serviceWorker.js');
    await navigator.serviceWorker.ready;
    if (!navigator.serviceWorker.controller) {
      await new Promise(resolve => navigator.serviceWorker.addEventListener('controllerchange',resolve,{once:true}));
    }
    return true;
  } catch { return false; }
})();
globalThis.sendReady = () => Promise.race([ready, new Promise(resolve=>setTimeout(()=>resolve(false),1500))]);
globalThis.sendWriter = async name => {
  if (!await globalThis.sendReady()) return;
  const {readable,writable} = new TransformStream();
  const channel = new MessageChannel();
  const path = '/_save/' + crypto.randomUUID();
  const connected = new Promise(resolve=>{
    const timeout=setTimeout(()=>resolve(false),2000);
    channel.port1.onmessage=()=>{clearTimeout(timeout);resolve(true)};
  });
  navigator.serviceWorker.controller.postMessage({path,name,readable},[readable,channel.port2]);
  if (!await connected) { await writable.abort(); return; }
  const link=document.createElement('a');
  link.href=path;
  link.target="_self";
  link.click();
  return writable.getWriter();
};
init().catch(error => {
  document.getElementById('status').textContent = typeof WebAssembly === 'undefined'
    ? 'Send requires WebAssembly. Please update your browser.'
    : String(error);
});
