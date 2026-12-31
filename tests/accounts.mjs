import http from 'node:http';
import assert from 'node:assert/strict';
import {spawn} from 'node:child_process';
import {once} from 'node:events';
import {createHash} from 'node:crypto';
import {setTimeout as sleep} from 'node:timers/promises';

let challenge;
const provider=http.createServer(async(req,res)=>{
 let body=''; for await(const chunk of req) body+=chunk;
 const data=body?JSON.parse(body):{};
 res.setHeader('content-type','application/json');
 switch(req.url){
 case '/.well-known/openid-configuration':
  res.end(JSON.stringify({authorization_endpoint:origin+'/auth',token_endpoint:origin+'/token',jwks_uri:origin+'/jwks'}));break;
 case '/token':
  assert.equal(createHash('sha256').update(data.code_verifier).digest('base64url'),challenge);
  assert.equal(data.code,'mock-code');
  res.end(JSON.stringify({access_token:'mock-token',expires_in:30}));break;
 case '/verify':
  assert.equal(data.token,'mock-token');
  res.end(JSON.stringify({scope:['https://identity.mozilla.com/apps/send'],user:'mock-user'}));break;
 default:res.writeHead(404);res.end();
 }
});
provider.listen(0,'127.0.0.1');
await once(provider,'listening');
const origin='http://127.0.0.1:'+provider.address().port;
const port=process.env.TEST_PORT||'18446';
const base='http://127.0.0.1:'+port;
const app=spawn('target/debug/send-server',[],{stdio:'inherit',env:{...process.env,PORT:port,BASE_URL:base,FXA_URL:origin,FXA_CLIENT_ID:'test',FXA_REQUIRED:'true'}});
const req=(path,params={})=>fetch(base+path,{redirect:'manual',...params});
const cookie=r=>r.headers.get('set-cookie').split(';')[0];
try{
 for(let i=0;i<60;i++){try{await req('/__heartbeat__');break}catch{await sleep(100)}}
 assert.equal((await req('/api/upload',{method:'POST'})).status,401);
 const login=await req('/login');
 assert.equal(login.status,303);
 const params=new URL(login.headers.get('location')).searchParams;
 challenge=params.get('code_challenge');
 const callback='/oauth?code=mock-code&state='+params.get('state');
 assert.equal((await req(callback)).status,401);
 const headers={cookie:cookie(login)};
 const session=await req(callback,{headers});
 assert.equal(session.status,303);
 assert.equal((await req(callback,{headers})).status,401);
 headers.cookie=cookie(session);
 assert.equal((await (await req('/config',{headers})).json()).ACCOUNTS.signedIn,true);
 const path='/api/filelist/1234567890abcdef';
 assert.equal((await req(path,{method:'POST',headers,body:'test'})).status,200);
 assert.equal(await (await req(path,{headers})).text(),'test');
 assert.equal((await req('/logout',{method:'POST',headers})).status,303);
 assert.equal((await req(path,{headers})).status,401);
 console.log('PASS mock OAuth, PKCE, account files, logout');
}finally{app.kill();provider.close()}
