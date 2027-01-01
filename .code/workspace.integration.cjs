'use strict';
// 可选组件联测，Node 22+ 与 jsdom 26。只运行本仓 UI，文件、Git 和本机接口全部用内存样本。
const {JSDOM}=require('jsdom');
const {test}=require('node:test'),assert=require('node:assert/strict'),vm=require('node:vm');
const path=require('node:path'),fs=require('node:fs');
const read=f=>fs.readFileSync(path.resolve(__dirname,'../app/ui',f),'utf8');
const [base,tree]=['星屿便签','试-Codex-筛选定位'].map(x=>'D:\\试验项目\\'+x);
const h1='a'.repeat(40),h2='b'.repeat(40);
const sleep=()=>new Promise(resolve=>setTimeout(resolve,40));
async function create(options={}){
  const dom=new JSDOM(read('index.html'),{runScripts:'outside-only',url:'http://tauri.localhost',pretendToBeVisual:true});
  const w=dom.window,d=w.document,ctx=dom.getInternalVMContext();
  const run=code=>vm.runInContext(code,ctx),load=f=>run(read(f));
  w.matchMedia=()=>({matches:false,addEventListener(){}});
  w.ResizeObserver=class{observe(){}disconnect(){}};
  Object.defineProperties(w.HTMLElement.prototype,{clientWidth:{get(){return 960}},offsetWidth:{get(){return 960}},clientHeight:{get(){return 670}}});
  w.HTMLElement.prototype.scrollIntoView=()=>{};
  w.HTMLElement.prototype.getBoundingClientRect=()=>({left:0,top:0,width:960,height:670,right:960,bottom:670});
  w.HTMLCanvasElement.prototype.getContext=()=>new Proxy({},{get:()=>()=>{}});
  w.HTMLDialogElement.prototype.showModal=function(){this.open=true};
  w.HTMLDialogElement.prototype.close=function(){this.open=false;this.dispatchEvent(new w.Event('close'))};
  if(options.saved)w.localStorage.setItem('canvas:workspace:1',options.saved);
  if(options.last)w.localStorage.setItem('vc202.lastCanvas',JSON.stringify(options.last));
  const requests=[];
  const branch=tree.split('\\').pop();
  const task={id:'task-1',title:'仅在支线的任务',state:'done',archive:'saved',protection:'local',acceptance:'pending',ai:'Codex',branch,files:['记录.md'],saved:['记录.md'],commit:h2,base:h1};
  const stamp=Date.parse('2026-12-29T00:00:00Z')/1000;
  const commits=[h1,h2].map((h,i)=>({h,p:i?[h1]:[],n:1,b:'',s:i?'支线新稿':'主线',d:new Date((stamp+i)*1000).toISOString(),ai:['codex'],f:[['A','记录.md']]}));
  const issues=Array.from({length:options.issues||0},(_,i)=>({code:'CONTENT_CHANGED',needsChoice:true,path:i+'.md',task:task.id,reason:'部分存档'}));
  const status=p=>({tasks:p===tree?[task]:[],mode:'B',paused:false,dirty:[],checked:stamp,alerts:p===tree?issues:[],events:[],decisions:[],branch:p===tree?branch:'main',head:p===tree?h2:h1,worktree:p.split('\\').pop()});
  const records=[{id:'old',source:'suggestion',state:'resolved',note:'已解决',updated:stamp},{id:'new',source:'suggestion',state:'open',note:'仍需核对',updated:stamp}];
  const seed={path:base,name:'星屿便签',head:'main',main:'main',branches:{main:h1,[branch]:h2},commits,flags:[],points:[],dirty:0,head_sha:h1};
  const alt={...seed,name:branch,head:branch,path:tree,head_sha:h2};
  w.cmd=async(cmd,args)=>{
    if(cmd==='software_update')return {version:'0.1.0-dev.2',state:{mode:'notify'},channel:'dev'};
    if(cmd==='scan')return [seed,alt];
    if(cmd==='guarded')return [];
    if(cmd==='origins')return {};
    if(cmd==='arrive')return null;
    if(cmd==='signature')return 'same';
    if(cmd==='newer')return null;
    const q=args?.request||{};requests.push(q);
    switch(q.action){
      case 'library':return {projects:[{id:'p',kind:'文本',name:'试验文本',locations:['工作盘/样本'],modified:stamp}],scan:{state:'done'},suggestions:[],notes:[],log:[],stamp:1};
      case 'studioOverview':if(options.startGate)await options.startGate;return {choices:{},markCounts:{p:2},settings:{quiet:true}};
      case 'seedGraph':return {commits,path:base,head_sha:h1,branches:{main:h1,[branch]:h2}};
      case 'protection':return {projects:[],history:[],failures:[]};
      case 'projects':return {paths:[base,tree]};
      case 'batch':return {items:[status(base),{...status(tree),alertCount:issues.length,alerts:issues.slice(0,8)}]};
      case 'decisions':return {decisions:[]};
      case 'reviewMarks':return records;
      case 'detail':return {history:[{name:'示例.md',path:'工作盘/样本/示例.md',size:100,modified:stamp,evidence:'样本'}]};
      case 'historyIndex':return {p:[]};
      case 'preferences':return q;
      case 'status':return status(q.path);
      default:throw Error(cmd+' '+q.action)
    }
  };
  w.__TAURI__={core:{invoke:w.cmd},window:{getCurrentWindow:()=>({isMaximized:async()=>false})}};
  // 按照桌面端实际入口的依赖与顺序运行，避免新组件被手工列举的脚本清单漏掉。
  for(const script of d.querySelectorAll('script[src]')){
    const file=script.getAttribute('src');
    assert.match(file,/^[\w-]+\.js$/);
    load(file)
  }
  const button=(re,root=d)=>[...root.querySelectorAll('button')].find(b=>re.test(b.textContent)||re.test(b.getAttribute('aria-label')||''));
  const click=async(re,root)=>{const b=button(re,root);assert.ok(b,'按钮 '+re);b.click();await sleep()};
  const by=id=>d.getElementById(id);
  await sleep();return {dom,w,d,by,button,click,requests,run}
}
test('首屏盘点很慢时仍能先打开更新页，盘点结束后不抢回画布',async t=>{
  const gate=Promise.withResolvers();
  const {dom,d,by,click}=await create({startGate:gate.promise});t.after(()=>dom.window.close());
  await click(/^设置/,by('lcNav'));await click(/^软件更新$/,by('preferences'));
  assert.ok(!by('preferences').hidden);
  gate.resolve();await sleep();await sleep();
  assert.ok(!by('preferences').hidden);
  assert.equal(d.querySelector('.pref-tab[aria-selected=true]').textContent,'软件更新');
  assert.equal(by('lcNav').querySelector('[data-place=pending] small'),null);
  await click(/^关闭设置$/,by('preferences'));
  await click(/^画布/,by('lcNav'));assert.ok(!by('studioHost').hidden);
});
test('Git 的第一个匹配不跳过，输入法确认不移动，换页返回仍可前后切换',async t=>{
  const {dom,click,by,w,run}=await create();t.after(()=>dom.window.close());
  await click(/^Git 历史$/,by('projectHead'));
  const q=by('q');
  const input=v=>{q.value=v;q.dispatchEvent(new w.Event('input',{bubbles:true}))};
  const enter=opts=>q.dispatchEvent(new w.KeyboardEvent('keydown',{bubbles:true,key:'Enter',...opts}));
  input('记录.md');assert.equal(by('qn').textContent,'1/2');
  enter({isComposing:true});assert.equal(run('sel?.h'),undefined);
  enter();assert.equal(run('sel.h'),h2);
  enter();assert.equal(run('sel.h'),h1);
  enter({shiftKey:true});assert.equal(run('sel.h'),h2);
  await click(/^设置/,by('lcNav'));await click(/^关闭设置$/,by('preferences'));
  assert.equal(q.value,'记录.md');assert.equal(run('sel.h'),h2);
  by('qNext').click();assert.equal(run('sel.h'),h1);
  input('无匹配');enter();assert.equal(run('sel.h'),h1);
  assert.equal(by('qSteps').hidden,true);
  input(h2.slice(0,8));enter();assert.equal(run('sel.h'),h2);
});
test('发展路线搜索按第一次回车打开版本并保留输入焦点',async t=>{
  const {dom,w,by,d,click}=await create();t.after(()=>dom.window.close());
  await click(/搜索版本 · Ctrl\+F/,by('projectHead'));
  const field=d.querySelector('.rt-find input');
  field.value='新稿';field.dispatchEvent(new w.Event('input'));await sleep();
  const enter=opts=>field.dispatchEvent(new w.KeyboardEvent('keydown',{bubbles:true,key:'Enter',...opts}));
  enter({isComposing:true});assert.equal(d.querySelector('.rt-drawer'),null);
  enter();assert.equal(d.querySelector('.rt-drawer h2').textContent,'支线新稿');
  assert.equal(d.activeElement,field);
  assert.ok(d.querySelector('.rt-find [aria-label="下一个匹配"]').disabled);
});
test('首屏就绪前最后一次导航覆盖默认启动选择',async t=>{
  const gate=Promise.withResolvers();
  const {dom,by,click}=await create({startGate:gate.promise});t.after(()=>dom.window.close());
  await click(/^任务与存档/,by('lcNav'));
  await click(/^设置/,by('lcNav'));await click(/^关闭设置$/,by('preferences'));
  await click(/^项目库/,by('lcNav'));
  gate.resolve();await sleep();await sleep();
  assert.ok(by('preferences').hidden);assert.ok(by('activity').hidden);
  assert.ok(by('lcNav').querySelector('[data-place=library][aria-current=true]'));
});
test('首页和待确认共用工作区，设置覆盖当前页面，筛选与展示偏好生效',async t=>{
  const {dom,click,by,button,d,w,run}=await create();t.after(()=>dom.window.close());
  const home=by('lcNav');assert.equal(home.querySelector('[data-place=pending] small'),null);
  await click(/^设置/,home);const pref=by('preferences');assert.equal(pref.hidden,false);
  await click(/松绿/,pref);assert.equal(d.documentElement.dataset.accent,'pine');
  await click(/^项目与画布$/,pref);await click(/^常用项目$/,pref);
  assert.equal(by('nav-common').parentElement.hidden,true);
  await click(/^播放与批注$/,pref);await click(/^默认静音$/,pref);
  assert.equal(JSON.parse(w.localStorage.getItem('canvas:workspace:1')).muted,true);
  await click(/恢复界面默认值/,pref);assert.equal(d.documentElement.dataset.accent,'clay');
  await click(/撤销恢复/,pref);assert.equal(d.documentElement.dataset.accent,'pine');
  assert.equal(d.querySelector('dialog[open]'),pref);
  await click(/^关闭设置$/,pref);
  await click(/^待确认/,home);
  assert.equal(home.querySelector('[data-place=pending] small'),null);assert.match(by('studioHost').textContent,/没有需要你决定的事/);
  assert.ok(!by('studioHost').textContent.includes('仍需核对'));
  await click(/^整理线索$/,by('studioHost'));
  assert.match(by('studioHost').textContent,/仍需核对/);
  assert.ok(!by('studioHost').textContent.includes('已解决'));
  assert.equal(button(/^设置/,home).isConnected,true);
  run('canvasSettings.open()');assert.equal(pref.hidden,false)
});
test('版本详情按提交找到支线任务，退出后保留路线和选择',async t=>{
  const {dom,d,by,click,requests}=await create();t.after(()=>dom.window.close());
  await click(/^星屿便签$/,by('lcNav'));
  await click(/支线新稿/,by('studioHost'));
  await click(/^任务记录$/,by('studioHost'));
  await click(/仅在支线的任务/,by('studioHost'));
  assert.equal(by('activity').hidden,false);
  assert.equal(requests.filter(q=>q.action==='status').at(-1).path,tree);
  assert.match(by('activityScope').textContent,/试-Codex-筛选定位/);
  assert.match(by('activityBody').textContent,/仅在支线的任务/);
  await click(/^返回上一页$/);
  assert.ok(d.querySelector('.rt-drawer'));assert.ok(!by('library').hidden)
});
test('无效的本地偏好只回退至安全默认值',()=>{
  const {sanitize}=require('../app/ui/preferences.js');
  const x=sanitize({accent:'red',columns:-1,muted:'true',blur:true,mode:'C',time:'22:00'});
  assert.equal(x.accent,'clay');assert.equal(x.columns,3);assert.equal(x.muted,false);assert.equal(x.blur,true);
  assert.ok(!('mode' in x||'time' in x))
});

test('只拉取摘要放不下的提示，首页和时间线待办数相同，切回窗口时设置按钮不丢焦点',async t=>{
  const {dom,click,by,button,requests,w,run}=await create({issues:9,saved:JSON.stringify({startup:'library'})});t.after(()=>dom.window.close());
  const nav=by('lcNav');
  assert.match(nav.textContent,/待确认1(?!\d)/);
  assert.deepEqual(requests.filter(r=>r.action==='status').map(r=>r.path),[tree]);
  const first=button(/^设置/,nav);first.focus();
  run('Date.now=()=>9000000000000');
  w.dispatchEvent(new w.Event('focus'));await sleep();assert.ok(first.isConnected);
  await click(/^时间线/,nav);
  assert.match(nav.textContent,/待确认1(?!\d)/)
});
test('偏好可跨窗口恢复、快捷键能打开设置，不改变项目写入权限',async t=>{
  const first=await create();t.after(()=>first.dom.window.close());
  first.run("canvasSettings.update({accent:'iris',density:'compact',columns:4,motion:'reduce',map:false,view:'list'})");
  first.run("canvasSettings.update({startup:'library'})");
  const saved=first.w.localStorage.getItem('canvas:workspace:1');
  const second=await create({saved});t.after(()=>second.dom.window.close());
  const {d,w,requests}=second;
  assert.equal(d.documentElement.dataset.accent,'iris');
  assert.equal(d.documentElement.dataset.motion,'reduce');
  assert.equal(d.documentElement.dataset.map,'hide');
  assert.equal(d.documentElement.dataset.density,'compact');
  assert.ok(d.querySelector('.ws-cards.ws-list'));
  w.dispatchEvent(new w.KeyboardEvent('keydown',{key:',',code:'Comma',ctrlKey:true}));
  assert.equal(second.by('preferences').hidden,false);
  assert.ok(!requests.some(r=>['mode','pause','settings','preferences'].includes(r.action)));
});
test('筛选菜单可以重置，搜索从版本详情返回后保留',async t=>{
  const {dom,click,by,d}=await create();t.after(()=>dom.window.close());
  await click(/^项目库$/,by('lcNav'));await click(/^筛选$/);
  const select=d.querySelector('select[aria-label="筛选项目类型"]');
  select.value='软件';select.onchange();assert.equal(d.querySelectorAll('.ws-card').length,1);
  await click(/^重置$/);await click(/^完成$/);assert.equal(d.querySelectorAll('.ws-card').length,2);
  const search=by('wsSearch');search.value='便签';search.oninput();
  await click(/^打开项目 星屿便签$/);
  await click(/^返回上一页$/);
  assert.equal(by('wsSearch').value,'便签');assert.equal(d.querySelectorAll('.ws-card').length,1)
});


test('首次打开直达画布；设置弹窗保留任务和三个视图的工作区，左栏、标题及选择保留',async t=>{
  const {dom,d,by,click,w}=await create();t.after(()=>dom.window.close());
  const nav=by('lcNav'),head=by('projectHead'),modes=head.querySelector('.vs-modes');
  const stable=()=>{
    assert.equal(nav,by('lcNav'));assert.equal(modes,by('projectHead').querySelector('.vs-modes'));
    assert.equal(by('library').hidden,false);assert.equal(d.querySelector('dialog[open]'),null)
  };
  assert.equal(d.querySelector('.vs-tab[aria-pressed=true]').dataset.mode,'route');
  assert.equal(by('nav-flow').getAttribute('aria-hidden'),'true');
  await click(/^管家与记录$/,nav);assert.equal(by('nav-flow').getAttribute('aria-hidden'),'false');
  await click(/^成果版本$/,head);stable();assert.ok(d.querySelector('.rt-gallery'));
  await click(/^发展路线$/,head);await click(/支线新稿/,by('studioHost'));
  await click(/^Git 历史$/,head);stable();assert.ok(!by('gitWorkspace').hidden);
  assert.equal(by('nav-flow').getAttribute('aria-hidden'),'false');
  assert.ok(by('lines').hidden);assert.equal(by('stage').closest('#lcPage'),by('lcPage'));
  assert.equal(JSON.parse(w.localStorage.getItem('vc202.lastCanvas')).view,'git');
  await click(/^发展路线$/,head);stable();
  assert.ok(d.querySelector('.rt-drawer')?.textContent.includes('支线新稿'));
  await click(/^任务与存档/,nav);stable();assert.equal(by('activity').hidden,false);
  const body=by('activityBody').firstChild;
  await click(/^设置/,nav);assert.ok(by('preferences').open);assert.ok(!by('activity').hidden);
  assert.equal(by('activityBody').firstChild,body);
  await click(/^关闭设置$/,by('preferences'));stable();assert.ok(!by('activity').hidden)
});
test('退出到上次的项目视图，无 Git 的项目不借用练习仓或显示空 Git 标签',async t=>{
  const a=await create({last:{id:'canvas',view:'git'}});t.after(()=>a.dom.window.close());
  assert.equal(a.by('gitWorkspace').hidden,false);
  const b=await create({last:{id:'p',view:'git'}});t.after(()=>b.dom.window.close());
  assert.equal(b.by('gitWorkspace').hidden,true);
  assert.ok(b.by('projectHead').querySelector('[data-mode=git]').hidden);
  assert.ok(b.by('lcRoute').textContent.includes('试验文本'))
});
test('偏好选择 Git 时即使上次看非 Git 项目也打开合法仓，缩起的工具组可按需展开',async t=>{
  const {dom,by,click,d}=await create({saved:'{"startup":"git"}',last:{id:'p',view:'gallery'}});t.after(()=>dom.window.close());
  assert.equal(by('gitWorkspace').hidden,false);
  const first=by('nav-organize');assert.equal(first.getAttribute('aria-hidden'),'true');
  await click(/^项目整理$/,by('lcNav'));
  assert.equal(first.getAttribute('aria-hidden'),'false');
  await click(/^试验区$/,by('lcNav'));assert.equal(by('gitWorkspace').hidden,true);
  await click(/^返回上一页$/);assert.equal(by('gitWorkspace').hidden,false);
  assert.equal(d.querySelectorAll('#lcNav').length,1)
});

test('从设置、任务和 Git 返回同一个节点时保留查询、缩放和详情页签',async t=>{
  const {dom,d,by,click,w}=await create();t.after(()=>dom.window.close());
  const entry=()=>d.querySelector('.rt-find input'),nav=by('lcNav');
  await click(/支线新稿/,by('studioHost'));
  await click(/^任务记录$/,by('studioHost'));
  await click(/搜索版本 · Ctrl\+F/,by('projectHead'));
  entry().value='支线';entry().dispatchEvent(new w.Event('input'));
  await click(/^放大$/,d.querySelector('.rt-stage .rt-toolbar'));
  const scale=d.querySelector('.rt-percent').textContent;
  const verify=()=>{
    assert.equal(entry().value,'支线');
    assert.ok(!entry().closest('.rt-find').hidden);
    assert.ok(d.querySelector('.rt-drawer')?.textContent.includes('仅在支线的任务'));
    assert.equal(d.querySelector('.rt-percent').textContent,scale);
  };
  verify();
  await click(/^设置/,nav);await click(/^关闭设置$/,by('preferences'));verify();
  await click(/^任务与存档/,nav);await click(/^返回上一页$/);verify();
  await click(/^Git 历史$/,by('projectHead'));await click(/^发展路线$/,by('projectHead'));verify();
  await click(/^项目库/,nav);await click(/打开项目 试验文本/,by('studioHost'));
  assert.notEqual(entry()?.value,'支线');
  await click(/^返回上一页$/);await click(/^返回上一页$/);verify();
});

test('Git 画布按工作树留住搜索与选中提交，空查询不会串到另一棵树',async t=>{
  const {dom,by,w,run}=await create({last:{id:'canvas',view:'git'}});t.after(()=>dom.window.close());
  assert.equal(run('repo.path'),base);
  const q=by('q');q.value='主线';q.dispatchEvent(new w.Event('input'));
  run("stopFly();pick(G.by.get('"+h1+"'));view={x:102,y:135,k:1.3};apply()");
  await run('gitPane.open('+JSON.stringify(tree)+')');await sleep();
  assert.equal(run('repo.path'),tree);assert.equal(q.value,'');
  q.value='支线';q.dispatchEvent(new w.Event('input'));
  await run('gitPane.open('+JSON.stringify(base)+')');await sleep();
  assert.equal(q.value,'主线');assert.equal(run('sel?.h'),h1);
  assert.equal(run('view.k'),1.3);
  await run('gitPane.open('+JSON.stringify(tree)+')');await sleep();
  assert.equal(q.value,'支线');
});
test('成果版本滚动位置在切回路线和打开设置后可恢复',async t=>{
  const {dom,d,by,click}=await create();t.after(()=>dom.window.close());
  const head=by('projectHead'),gallery=()=>d.querySelector('.rt-gallery');
  await click(/^成果版本$/,head);gallery().scrollTop=122;
  await click(/^发展路线$/,head);await click(/^成果版本$/,head);
  assert.equal(gallery().scrollTop,122);
  await click(/^设置/,by('lcNav'));await click(/^关闭设置$/,by('preferences'));
  assert.equal(gallery().scrollTop,122)
});
