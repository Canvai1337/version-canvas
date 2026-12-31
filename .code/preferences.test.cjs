'use strict';
// 整页联测需要 jsdom 26；不调用桌面程序或读写项目数据。
const {test}=require('node:test');
const assert=require('node:assert/strict');
const fs=require('node:fs'),path=require('node:path');
const {sanitize}=require('../app/ui/preferences.js');
const key='canvas:workspace:1';
const code=fs.readFileSync(path.resolve(__dirname,'../app/ui/preferences.js'),'utf8');
function mount(t,previous){
  const {JSDOM}=require('jsdom');
  const dom=new JSDOM('<section id="library"><dialog id="preferences" hidden></dialog></section>',{runScripts:'outside-only',url:'https://tauri.localhost/'});
  t.after(()=>dom.window.close());
  const w=dom.window,d=w.document,p=d.querySelector('#preferences'),requests=[],changed=[];
  w.HTMLDialogElement.prototype.showModal=function(){this.open=true};
  w.HTMLDialogElement.prototype.close=function(){this.open=false};
  w.canvasVersion='0.1.0';
  const query=new w.EventTarget();query.matches=true;
  w.matchMedia=()=>query;
  if(previous)w.localStorage.setItem(key,previous);
  w.eval(code+'\nwindow.prefTest=canvasSettings;');
  const settings=w.prefTest;
  settings.bind({openSettings:group=>requests.push(group),navigate:name=>requests.push(name),refresh:(v,old)=>changed.push([v,old])});
  const render=group=>{p.hidden=false;settings.render(group)};
  const item=name=>{
    const b=[...p.querySelectorAll('button,select')].find(el=>(el.getAttribute('aria-label')||el.textContent)===name);
    assert.ok(b,name);return b
  };
  const select=(name,val)=>{const s=item(name);s.value=val;s.dispatchEvent(new w.Event('change'))};
  return {w,d,p,item,select,settings,query,render,requests,changed};
}
test('保留已知显示偏好，旧版记录补齐启动页，拒绝未定义的权限字段',()=>{
  const before=sanitize({motion:'reduce',columns:5,common:false,mode:'C',paused:true,cloudSchedule:true});
  assert.equal(before.startup,'last');
  assert.equal(before.motion,'reduce');assert.equal(before.columns,5);assert.equal(before.common,false);
  for(const key of ['mode','paused','cloudSchedule'])assert.ok(!(key in before));
  assert.equal(sanitize({startup:'unsupported'}).startup,'last');
});
let domTest=test;
try{require.resolve('jsdom')}catch{domTest=(name,fn)=>test(name,{skip:'整页联测需要 jsdom 26'},fn)}
domTest('搜索设置时只保留匹配分类，无结果时不展示无关开关，清空搜索后可以继续切换',t=>{
  const {w,p,render,item,changed}=mount(t);render();
  const search=p.querySelector('.pref-search input');
  const filter=q=>{search.value=q;search.dispatchEvent(new w.Event('input'))};
  const matched=()=>Array.from(p.querySelectorAll('.pref-tab:not([hidden])'),b=>b.dataset.group);
  filter('小地图');assert.deepEqual(matched(),['workspace']);
  assert.ok(item('画布小地图').closest('.pref-hit'));
  filter('没有这项');assert.deepEqual(matched(),[]);
  assert.ok(p.querySelector('.pref-pane').hidden&&!p.querySelector('.pref-empty').hidden);
  item('清空搜索').click();assert.equal(matched().length,7);
  assert.equal(p.querySelector('.pref-pane').hidden,false);
  filter('版本');assert.deepEqual(matched(),['about']);
  assert.equal(p.querySelector('#prefTitle').textContent,'关于');
  assert.equal(changed.length,0)
});
domTest('设置使用独立弹窗，快捷键避开其他确认窗口',t=>{
  const {w,d,p,settings,requests,render}=mount(t);
  const hotkey=()=>w.dispatchEvent(new w.KeyboardEvent('keydown',{code:'Comma',ctrlKey:true}));
  settings.open('workspace');assert.deepEqual(requests,['workspace']);assert.equal(p.hidden,true);
  render(requests[0]);
  assert.equal(p.querySelector('[aria-selected=true]').textContent,'项目与画布');
  assert.ok(p.open);settings.dismiss();assert.ok(p.hidden&&!p.open);
  const dialog=d.createElement('dialog');dialog.setAttribute('open','');d.body.append(dialog);
  hotkey();assert.equal(requests.length,1);
  dialog.remove();hotkey();assert.deepEqual(requests,['workspace','appearance']);
});
domTest('切换动效跟随系统且可预览，手动选择优先，设置可恢复和撤销',t=>{
  const {w,d,p,query,settings,item,render}=mount(t);
  render();
  const data=d.documentElement.dataset,graph=p.querySelector('.pref-graph');
  assert.equal(data.motion,'full');
  item('跟随系统').click();assert.equal(data.motion,'reduce');
  const prev=graph.classList.contains('pref-alt');item('预览界面切换').click();assert.notEqual(graph.classList.contains('pref-alt'),prev);
  item('轻盈').click();assert.equal(data.motion,'full');
  item('减少动效').click();
  query.matches=false;query.dispatchEvent(new w.Event('change'));assert.equal(data.motion,'reduce');
  item('跟随系统').click();assert.equal(data.motion,'full');
  item('松绿').click();assert.equal(data.accent,'pine');
  item('紧凑').click();assert.equal(data.density,'compact');
  item('恢复界面默认值').click();assert.equal(data.accent,'clay');assert.equal(data.density,'standard');
  item('撤销恢复').click();assert.equal(data.accent,'pine');assert.equal(data.density,'compact');
  assert.deepEqual(JSON.parse(w.localStorage.getItem(key)),{...settings.current});
});
domTest('启动位置、项目视图和播放参数跨次加载保存；列表禁用列数选择',t=>{
  const a=mount(t);a.render('workspace');
  a.select('启动时打开','git');a.select('每行卡片数','5');a.item('列表').click();
  assert.equal(a.item('每行卡片数').disabled,true);
  a.item('常用项目').click();a.item('画布小地图').click();
  a.item('播放与批注').click();a.item('默认静音').click();
  a.select('默认播放速度','1.5');a.item('视频音轨波形').click();a.item('切换窗口时暂停').click();
  const b=mount(t,a.w.localStorage.getItem(key));b.render('workspace');
  assert.equal(b.item('启动时打开').value,'git');assert.equal(b.item('每行卡片数').value,'5');
  assert.equal(b.item('每行卡片数').disabled,true);b.item('卡片').click();
  assert.equal(b.item('每行卡片数').disabled,false);
  assert.deepEqual({...b.settings.current},sanitize({startup:'git',columns:5,common:false,map:false,muted:true,speed:1.5,waveform:false,blur:true}));
});
domTest('页签支持键盘定位，协作入口只跳转，不改权限或云端任务',t=>{
  const {w,p,render,requests,changed,item}=mount(t);
  render('appearance');
  const tablist=p.querySelector('[role=tablist]');
  const nav=key=>tablist.dispatchEvent(new w.KeyboardEvent('keydown',{key}));
  nav('End');assert.equal(p.querySelector('[aria-selected=true]').textContent,'关于');
  assert.ok(p.querySelector('.pref-version').textContent.startsWith('V0.1  ·'));
  nav('ArrowUp');assert.equal(p.querySelector('[aria-selected=true]').textContent,'快捷键');
  nav('ArrowUp');nav('ArrowUp');assert.equal(p.querySelector('[aria-selected=true]').textContent,'协作与保护');
  for(const name of ['任务与存档','备份与恢复','Dot 管理中心','已忽略项目','整理记录']){
    render('safety');item('打开'+name).click();assert.ok(!p.open&&p.hidden)
  }
  assert.deepEqual(requests,['tasks','protect','dot','hidden','log']);assert.equal(changed.length,0);
  render('safety');p.querySelector('[role=tablist]').dispatchEvent(new w.KeyboardEvent('keydown',{key:'Home'}));assert.equal(p.querySelector('[aria-selected=true]').textContent,'外观');
});
