'use strict';
const {test}=require('node:test'), assert=require('node:assert/strict');
const {JSDOM}=require('jsdom'),fs=require('node:fs'),path=require('node:path');
const next=()=>new Promise(done=>setImmediate(done));
async function setup(t,result=null){
  const dom=new JSDOM('<dialog id="preferences"></dialog>',{runScripts:'outside-only',url:'https://tauri.localhost'});
  const w=dom.window,p=w.document.querySelector('dialog'),requests=[];
  w.HTMLDialogElement.prototype.showModal=function(){this.open=true};
  w.HTMLDialogElement.prototype.close=function(){this.open=false};
  w.canvasVersion='0.1.0-dev.56';
  t.after(()=>w.close());
  w.matchMedia=()=>({matches:false});
  const status={version:'0.1.0-dev.1',channel:'dev',installable:false,state:{mode:'notify',checked:0,result}};
  const handle=async(cmd,{request:q})=>{
    assert.equal(cmd,'software_update');requests.push(q);
    if(q.action==='mode')status.state.mode=q.mode;
    if(q.action==='skip')status.state.skipped=q.undo?null:q.version;
    if(q.action==='check')status.checking=true;
    return status;
  };
  w.__TAURI__={core:{invoke:handle}};
  for(const name of ['updates','preferences'])w.eval(fs.readFileSync(path.join(__dirname,'../app/ui/'+name+'.js'),'utf8')+(name==='preferences'?'\nwindow.prefs=canvasSettings;':''));
  w.prefs.bind({});
  w.prefs.render('updates');await next();
  const button=label=>Array.from(p.querySelectorAll('button')).find(b=>b.textContent===label);
  return {p,w,requests,status,button};
}
test('更新页只取本机状态，用户触发单次检查，断网可重试',async t=>{
  const {p,w,requests,status,button}=await setup(t);
  assert.deepEqual(requests.map(q=>q.action),['status']);
  assert.match(p.textContent,/0\.1\.0/);
  button('立即检查').click();button('立即检查').click();await next();
  assert.equal(requests.filter(q=>q.action==='check').length,1);
  status.checking=false;status.state.failure='offline';
  w.dispatchEvent(new w.Event('canvas-update-change'));await next();
  assert.match(p.textContent,/暂时连不上/);
  assert.ok(!button('立即检查').disabled);
  w.prefs.render('appearance');
  w.dispatchEvent(new w.Event('canvas-update-change'));await next();
  assert.ok(button('轻盈'));assert.ok(!button('立即检查'));
});
test('发布说明仅为文本，切换偏好、跳过和撤销不触发下载',async t=>{
  const {p,requests,button}=await setup(t,{kind:'available',candidate:{version:'0.1.0-dev.2',size:1024,notes:'<img src=x onerror=alert(1)>',published:'2026-12-29T00:00:00Z'}});
  assert.ok(!p.querySelector('img'));assert.match(p.textContent,/<img/);
  button('跳过本版').click();await next();button('取消跳过').click();await next();
  const mode=p.querySelector('select[aria-label="更新方式"]');
  for(const m of ['manual','auto','notify']){mode.value=m;mode.onchange();await next()}
  button('恢复界面默认值').click();await next();
  assert.deepEqual(requests.map(q=>q.action),['status','skip','skip','mode','mode','mode']);
  assert.ok(!button('下载并安装')||button('下载并安装').disabled);
});
