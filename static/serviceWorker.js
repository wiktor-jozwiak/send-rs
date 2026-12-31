// One-use, random local URLs. No encryption keys, passwords or cache entries.
const pending=new Map();
self.addEventListener('install',event=>event.waitUntil(self.skipWaiting()));
self.addEventListener('activate',event=>event.waitUntil(self.clients.claim()));
self.addEventListener('message',event=>{
  const {path,name,readable}=event.data||{};
  if (!/^\/_save\/[0-9a-f-]{36}$/.test(path) || !(readable instanceof ReadableStream)
      || typeof name!=='string' || !event.ports[0] || !event.source?.id) return;
  const timeout=setTimeout(()=>{pending.delete(path);readable.cancel().catch(()=>{});},30000);
  pending.set(path,{name,readable,timeout,client:event.source.id});
  event.ports[0].postMessage(true);
});
self.addEventListener('fetch',event=>{
  const url=new URL(event.request.url);
  if (url.origin!==self.location.origin || !url.pathname.startsWith('/_save/')) return;
  const file=pending.get(url.pathname);
  if (!file || event.request.method!=='GET' || (event.clientId && event.clientId!==file.client)) {
    event.respondWith(new Response(null,{status:404}));
    return;
  }
  clearTimeout(file.timeout);
  pending.delete(url.pathname);
  const name=encodeURIComponent(file.name).replace(/['()*]/g,c=>'%'+c.charCodeAt(0).toString(16));
  event.respondWith(new Response(file.readable,{headers:{
    'Content-Type':'application/octet-stream',
    'Content-Disposition':"attachment; filename*=UTF-8''"+name,
    'X-Content-Type-Options':'nosniff',
    'Cache-Control':'no-store'
  }}));
});
