'use strict';
const {test}=require('node:test'),assert=require('node:assert/strict'),vm=require('node:vm');
const path=require('node:path'),fs=require('node:fs');
const read=name=>fs.readFileSync(path.resolve(__dirname,'../app/ui',name),'utf8');
const code=read('app.js');
test('分支缩写保留末尾、完整字素和原名，缩写冲突时显示全称',()=>{
  const refs=vm.runInNewContext(read('ref-label.js')+'\nrefLabel');
  const family='👨‍👩‍👧‍👦',a='试-Codex-城市印象的第十六份内部审阅稿-夜色'+family;
  assert.equal(refs.split(a).join(''),a);
  assert.ok(refs.compact(a,12).endsWith('夜色'+family));
  assert.equal(refs.compact('main',10),'main');
  const alias=['试-Codex-第一种布局-夜色版','试-Codex-第二种布局-夜色版'];
  assert.deepEqual([...refs.choices(alias)],alias)
});
const js=vm.createContext({});
vm.runInContext(code.slice(code.indexOf('function gitBranchRows'),code.indexOf('const gitIcons=')),js);
test('上千分支仅首批渲染 30 项，搜索可达共享同一提交的每条线',()=>{
  const branches={'main':'a','开发':'b'};
  for(let i=0;i<1500;i++)branches['试-Codex-方案'+i]='b';
  const graph={by:new Map([['a',{i:0}],['b',{i:1}]]),chains:[]};
  const rows=js.gitBranchRows({head:'开发',main:'main',branches},graph);
  assert.equal(rows.length,1502);assert.equal(rows[0].name,'开发');assert.equal(rows[1].name,'main');
  assert.equal(js.gitMatches(rows,'').visible.length,30);
  assert.equal(js.gitMatches(rows,'').total,1502);
  assert.equal(js.gitMatches(rows,'方案1499 codex').visible[0].name,'试-Codex-方案1499');
  assert.equal(js.gitMatches(rows,'主线').visible[0].hash,'a');
  assert.equal(js.gitMatches(rows,'当前').total,1)
});
test('仅返回明确的工作树，找不到指定目录时避开示例与其它树',()=>{
  const a={path:'X:\\试验项目\\星屿便签'},b={path:'X:\\试验项目\\试-Codex-方案'},list=[{path:'示例',demo:true},b,a];
  assert.equal(js.gitChoice(list,null,null),a);assert.equal(js.gitChoice(list,null,b.path),b);
  assert.equal(js.gitChoice(list,a.path,b.path),a);
  assert.equal(js.gitChoice(list,'示例',b.path),undefined);
  assert.equal(js.gitChoice(list,'目录失联',a.path),undefined);
  assert.equal(js.gitChoice(list.slice(0,2),null,'已离线'),undefined)
});
let JSDOM;
try{JSDOM=require('jsdom').JSDOM}catch{}
test('Git 内页在原布局中查分支、导航、切树、收起、重开，未经确认不触发 Git 写操作',{skip:!JSDOM},async t=>{
  const dom=new JSDOM(read('index.html'),{runScripts:'outside-only',url:'http://tauri.localhost',pretendToBeVisual:true});
  t.after(()=>dom.window.close());
  const w=dom.window,d=w.document,ctx=dom.getInternalVMContext(),el=id=>d.getElementById(id);
  w.ResizeObserver=class{observe(){}};
  w.HTMLElement.prototype.scrollIntoView=()=>{};
  w.HTMLElement.prototype.getBoundingClientRect=()=>({height:640,width:1180,left:0,top:0,right:1180,bottom:640});
  w.HTMLCanvasElement.prototype.getContext=()=>new Proxy({},{get:()=>()=>{}});
  w.HTMLDialogElement.prototype.showModal=function(){this.open=true};
  const comm=(h,p)=>({h,p,s:'方案'+h,d:'2026-12-29T00:10:01',ai:['codex'],f:[],n:0,b:''});
  const tree={name:'星屿便签',path:'X:\\试验项目\\星屿便签',head:'main',main:'main',head_sha:'a',branches:{main:'a',feature:'b',shared:'b'},commits:[comm('a',[]),comm('b',['a'])],points:[],flags:[],dirty:0};
  const work={...tree,name:'新工作树',path:'X:\\试验项目\\新工作树',head:'feature',head_sha:'b',dirty:2};
  const cmds=[];
  w.__TAURI__={window:{getCurrentWindow:()=>({isMaximized:async()=>false})},core:{invoke:async(cmd,args)=>{
    cmds.push(cmd);
    if(cmd==='scan')return [tree,work];
    if(cmd==='guarded')return [];
    if(cmd==='origins')return {};
    if(cmd==='arrive')return null;
    if(cmd==='signature')return 'ok';
    throw Error('不应执行 '+cmd)
  }}};
  const run=s=>vm.runInContext(s,ctx);
  for(const f of ['who.js','more.js','renew.js','graph-keys.js','ref-label.js','git-overview.js','app.js'])run(read(f));
  const panel=run('gitPane'),host=el('gitWorkspace'),nav=el('lcNav');
  host.hidden=false;assert.ok(await panel.open());
  assert.equal(el('library').hidden,false);
  assert.equal(panel.currentPath(),tree.path);
  assert.equal(el('lines').hidden,true);el('gpBranches').click();
  assert.equal(el('lines').hidden,false);assert.equal(el('lines').querySelectorAll('.gp-locate').length,3);
  const search=el('lines').querySelector('input'),locators=[...el('lines').querySelectorAll('.gp-locate')];
  const press=(key,rest={})=>search.dispatchEvent(new w.KeyboardEvent('keydown',{bubbles:true,cancelable:true,key,...rest}));
  assert.equal(el(search.getAttribute('aria-activedescendant')),locators[0]);
  press('ArrowDown');
  assert.equal(el(search.getAttribute('aria-activedescendant')),locators[1]);
  press('Escape',{isComposing:true});press('Enter',{keyCode:229});
  assert.equal(el('lines').hidden,false);
  search.value='shared';search.oninput();
  assert.equal(el('lines').querySelectorAll('.gp-locate').length,1);
  el('lines').querySelector('.gp-locate').click();assert.equal(el('info').hidden,false);
  assert.equal(el('lines').hidden,true);assert.equal(panel.currentPath(),tree.path);
  assert.equal(el('info').querySelector('.gp-branch-label').textContent,'shared');
  el('info').querySelector('summary').click();
  await new Promise(ok=>setTimeout(ok,15));
  assert.equal(el('info').querySelector('.gp-ref').value,'shared');
  run("open({...repo,branches:{...repo.branches,shared:'a'}},true)");
  assert.equal(el('info').querySelector('.gp-ops').open,false);
  assert.match(el('info').querySelector('.gp-moved').textContent,/重新选择/);
  el('info').querySelector('summary').click();
  await new Promise(ok=>setTimeout(ok,15));
  const stale=el('info').querySelector('.gp-ref');
  assert.equal(stale.value,'');
  assert.equal(el('info').querySelector('.gp-ref-actions').childElementCount,0);
  stale.value='feature';stale.onchange();
  assert.ok(!el('info').querySelector('.gp-moved'));
  assert.ok(el('info').querySelector('.gp-ref-actions').childElementCount>0);
  el('gpBranches').click();el('lines').querySelector('[aria-label="打开工作树 feature"]').click();
  await new Promise(ok=>setTimeout(ok,30));
  assert.equal(panel.currentPath(),work.path);
  assert.match(el('act').textContent,/存一版.*2/);
  el('gpMore').click();assert.match(el('gpActions').textContent,/查找文件历史/);assert.match(el('gpActions').textContent,/本地备份点/);
  assert.equal(el('lcNav'),nav);panel.close();host.hidden=true;assert.equal(el('gpActions').hidden,true);
  host.hidden=false;
  assert.equal(await panel.open('X:\\不存在'),false);assert.equal(panel.currentPath(),null);
  assert.ok(await panel.open(tree.path,'a'));assert.equal(el('info').hidden,false);
  assert.ok(cmds.every(x=>['scan','guarded','origins','arrive','signature'].includes(x)))
});
