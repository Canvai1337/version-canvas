'use strict';
// 使用实际前端函数和可控的异步返回顺序，不启动正式程序。
const test = require('node:test');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const fs = require('node:fs');
const path = require('node:path');
function section(file, start, end) {
  const src = fs.readFileSync(path.join(__dirname,'../app/ui',file),'utf8');
  const a = src.indexOf(start), b = src.indexOf(end,a+1);
  assert.ok(a >= 0 && b > a);
  return src.slice(a,b);
}
function setup() {
  const repos = ['A','B'].map(path=>({path,seen:path,dirty:0,commits:[path],points:[],busy:false}));
  const c = {repo:repos[0],repos,DEMO:{path:'demo'},list(){},loadOrigins(){},open(r){c.repo=r},
    document:{querySelector:()=>null},working:false,bar(){},dlg:{open:false},call:()=>new Promise(done=>c.done=done)};
  vm.createContext(c);
  vm.runInContext(section('app.js','let scanning=0;','async function tick()') + '\n' +
    section('more.js','async function sure(','/* ---------- 自动备份点'),c);
  return c;
}
test('扫描途中从 A 切到 B，不会把 A 替换为另一份 B',async()=>{
  const c=setup(),pending=c.scan(false);
  c.repo=c.repos[1];c.done(c.repos.map(r=>({...r,same:true,commits:[]})));
  await pending;
  assert.equal(c.repos.map(r=>r.path).join(','),'A,B,demo');
  assert.equal(c.repo.path,'B');
  assert.equal(c.repos[0].commits[0],'A');
});
test('只改变忙碌或错误状态也会刷新',async()=>{
  for(const field of ['busy','error']){
    const c=setup(), pending=c.scan(false);
    c.done(c.repos.map(r=>({...r,same:true,[field]:true})));await pending;
    assert.ok(c.repo[field] && c.repos[0][field]);
  }
});
test('检查活动失败时不返回继续确认',async()=>{
  const c=setup();let message;
  c.call=async()=>{throw Error('unavailable')};
  c.ask=o=>{message=o;return true};
  assert.equal(await c.sure({title:'切换',ok:'继续'}),null);
  assert.match(message.title,/暂停/);
  assert.ok(!message.ok);
});

test('存档只发送勾选文件及其预览标识',async()=>{
  const c=setup(); c.repo.head='main';let sent;
  Object.assign(c,{
    call:async()=>[{path:'doc.txt',stamp:'v1',kind:'修改',size:3},{path:'draft.txt',stamp:'v2',kind:'新增',size:1,warn:'单独确认'}],
    h:()=>({dispatchEvent(){}}),Event:class{},tree:()=>()=>{},fmt:String,draft:()=>'说明',MANY:30,
    ask:async o=>o.build({dispatchEvent(){}})(),doing:(cmd,data)=>{sent=data}
  });
  vm.runInContext(section('app.js','async function askCommit(','/* ---------- 把文件夹加进来'),c);
  await c.askCommit();
  assert.deepEqual(JSON.parse(JSON.stringify(sent.files)),[{path:'doc.txt',stamp:'v1'}]);
});
test('存档列出无法读取的具体路径，勾选文件夹时也跳过它',async()=>{
  const c=setup(),nodes=[];c.repo.head='main';
  const blocked={path:'素材/aux.png',kind:'新增',size:0,blocked:true,warn:'Windows 保留名',stamp:'bad'};
  const good={path:'素材/auxiliary.png',kind:'新增',size:5,blocked:false,stamp:'ok'};
  let sent;
  Object.assign(c,{
    call:async()=>[blocked,good],Event:class{},fmt:String,draft:()=>'说明',MANY:30,
    h(tag,cls,txt){const n={tag,cls,txt,style:{},setAttribute(k,v){this[k]=v}};nodes.push(n);return n},
    ask:async o=>{
      const get=o.build({dispatchEvent(){}});
      assert.ok(nodes.some(n=>n.tag==='div'&&n.txt?.includes('素材/aux.png')&&n.txt.includes('保留名')));
      assert.equal(nodes.find(n=>n['aria-label']===blocked.path).disabled,true);
      const folder=nodes.find(n=>n.tag==='input'&&n['aria-label']==='新文件');
      folder.onchange();folder.onchange();
      assert.ok(!blocked.on&&good.on&&o.ready());
      return get()
    },
    doing:(cmd,data)=>{sent=data}
  });
  vm.runInContext(section('app.js','function tree(','/* ---------- 把文件夹加进来'),c);
  await c.askCommit();
  assert.deepEqual(JSON.parse(JSON.stringify(sent.files)),[{path:good.path,stamp:'ok'}]);
});
test('只有禁用项时即使填写说明也不能提交',async()=>{
  const c=setup();c.repo.head='main';
  const file={path:'aux.txt',blocked:true,kind:'新增',size:0,warn:'Windows 保留名'};
  let checked=false;
  Object.assign(c,{
    call:async()=>[file],Event:class{},fmt:String,MANY:30,tree:()=>()=>{},h:()=>({}),
    ask:async o=>{
      const get=o.build({dispatchEvent(){}});
      assert.equal(o.ready(),false);
      assert.equal(get().files.length,0);
      checked=true
    },
    doing:()=>assert.fail('不应该发起提交')
  });
  vm.runInContext(section('app.js','async function askCommit(','/* ---------- 把文件夹加进来'),c);
  await c.askCommit(true);assert.ok(checked);
});
test('读取期间不重复发起请求，仓库出错时恢复操作并显示原因',async()=>{
  const c=setup();c.repo.head='main';let calls=0,fail,err;
  c.call=()=>{calls++;return new Promise((resolve,reject)=>{fail=reject})};
  c.ask=o=>{err=o};
  vm.runInContext(section('app.js','async function askCommit(','/* ---------- 把文件夹加进来'),c);
  const pending=c.askCommit();await c.askCommit();
  assert.equal(calls,1);
  fail(Error('Git 不可用'));await pending;
  assert.equal(c.working,false);
  assert.match(err.text,/Git 不可用/);
});
test('读取中或存档窗口打开后换支线，旧清单不能提交到新位置',async()=>{
  for (const moment of ['read','dialog']){
    const c=setup();Object.assign(c.repo,{head:'main',refs:'old'});
    const moved=()=>{c.repo={...c.repo,head:'other',refs:'new'}};
    let preview=false,sent=false;
    Object.assign(c,{
      call:async()=>{if(moment==='read')moved();return [{path:'a.txt',kind:'修改',size:1,stamp:'id'}]},
      ask:async o=>{if(!o.build)return;preview=true;moved();return {files:[{path:'a.txt',stamp:'id'}],message:'第一版'}},
      doing:()=>{sent=true},toast(){},MANY:30
    });
    vm.runInContext(section('app.js','async function askCommit(','/* ---------- 把文件夹加进来'),c);
    await c.askCommit();
    assert.equal(preview,moment==='dialog');
    assert.equal(sent,false);
    assert.equal(c.working,false);
  }
});
test('恢复必须经确认，成功后打开新目录并报告备份点',async()=>{
  for(const confirm of [false,true]){
    const c=setup(),dirs=['source.git','destination'],commands=[],messages=[];
    Object.assign(c,{bar(){},ask:async o=>{messages.push(o);return confirm},
      call:async(cmd,params)=>{if(cmd==='pick_folder')return dirs.shift();commands.push([cmd,params]);return 'destination/recovered'},
      scan:async()=>c.repos.push({path:'destination/recovered',points:['p']})
    });
    vm.runInContext(section('more.js','async function askRecover()','/* ---------- 备份 ----------'),c);
    await c.askRecover();
    assert.equal(c.working,false);
    assert.equal(commands.length,confirm?1:0);
    if(confirm){
      assert.equal(c.repo.path,'destination/recovered');
      assert.deepEqual(JSON.parse(JSON.stringify(commands)),[['recover_backup',{source:'source.git',parent:'destination'}]]);
      assert.match(messages.at(-1).text,/取回 1 个备份点/);
    }
  }
});
test('当前项目消失时退回只读示例，避免留在旧画布',async()=>{
  const c=setup(), b=c.repos[1];let msg;
  c.toast=t=>msg=t;
  const p=c.scan(false);c.done([b]);await p;
  assert.equal(c.repo,c.DEMO);
  assert.match(msg,/目录/);
});

function trialPanel(state,adapter) {
  const sent=[], ids=new Map(), project={path:'试验项目\\星屿便签'};
  function node(tag,cls,text,parent) {
    const el={tag,textContent:text,children:[],dataset:{},value:'',
      setAttribute(k,v){this[k]=v},removeAttribute(k){delete this[k]},
      replaceChildren(){this.children=[]},showModal(){this.open=true},
      focus(){},scrollIntoView(){},querySelector(){return undefined}};
    if(parent)parent.children.push(el);
    return el;
  }
  const $=id=>{
    if(!ids.has(id))ids.set(id,node('div'));
    return ids.get(id);
  };
  function all(el){return [el,...el.children.flatMap(all)]}
  const find=text=>all($('activityBody')).concat(all($('activityTools'))).find(el=>el.textContent===text);
  const next=()=>new Promise(resolve=>setImmediate(resolve));
  async function press(text){
    const b=find(text);
    assert.ok(b,'没有找到 '+text);
    if(b.type==='submit')all($('activityBody')).find(el=>el.tag==='form').onsubmit({preventDefault(){}});
    else b.onclick();
    await next();
  }
  const call=async(command,{request})=>{
    assert.equal(command,'activity');
    sent.push(request);
    if(adapter&&request.action!=='status')return adapter(request,state);
    switch(request.action){
      case 'preview': return {ticket:'review-1',head:state.head,branch:state.branch,files:['说明.md'],message:request.message};
      case 'save': state.tasks[0].commit='abcd1234';return {commit:'abcd1234'};
      case 'status':return state;
      case 'mode':state.mode=request.mode;return {};
      default:throw Error(request.action);
    }
  };
  const c={$,repo:project,working:false,h:node,call,crypto:require('node:crypto'),
    go2(text,fn,p){const el=node('button','',text,p);el.onclick=fn;return el},
    document:{querySelector(){return null}},addEventListener(){}};
  vm.runInNewContext(fs.readFileSync(path.join(__dirname,'../app/ui/activity.js'),'utf8')+'\nObject.assign(this,{taskFiles,taskMode});',c);
  const fields=tag=>all($('activityBody')).filter(n=>n.tag===tag);
  return {sent,c,find,press,fields,async open(){$('bActivity').onclick();await next()}};
}
function readyTask(){
  return {branch:'main',head:'abcd',dirty:['说明.md'],events:[],mode:'B',
    tasks:[{id:'t1',ai:'用户',title:'完善说明',state:'done',files:['说明.md'],base:'abcd',branch:'main'}]};
}
test('试用版默认只给建议，确认启用后需重新预览，再凭票据存档',async()=>{
  const p=trialPanel(readyTask());
  await p.open();
  await p.press('预览存档');await p.press('核对清单');
  assert.ok(!p.find('确认存档'));
  await p.press('查看存档设置');await p.press('启用统一执行');
  assert.ok(!p.sent.some(r=>r.action==='mode'));
  await p.press('确认开启');
  await p.press('任务 1');await p.press('预览存档');await p.press('核对清单');
  await p.press('确认存档');
  const writes=p.sent.filter(r=>r.action!=='status');
  assert.deepEqual(writes.map(r=>r.action),['preview','mode','preview','save']);
  assert.equal(writes.at(-1).ticket,'review-1');
  assert.ok(writes.every(r=>r.path===p.c.repo.path && r.requestId));
  assert.equal(new Set(writes.map(r=>r.requestId)).size,writes.length);
  assert.ok(p.find('定位到画布')&&!p.find('预览存档'));
});
test('暂停状态不显示写入入口，未正常结束或已换线的任务不能存档',async()=>{
  for(const change of [{paused:true},{state:'stop'},{state:'run'},{state:'ask'},{switched:true}]){
    const data=readyTask();data.mode='C';data.paused=!!change.paused;
    if(change.state)data.tasks[0].state=change.state;
    if(change.switched)data.branch='其他分支';
    const p=trialPanel(data);
    await p.open();
    assert.ok(!p.find('预览存档')&&!p.find('确认存档'));
    if(data.paused)assert.ok(!p.find('开独立工作树'));
    assert.ok(p.find('完善说明'));
  }
});
test('任务清单规范化路径并去重，暂停提示优先于模式标签',()=>{
  const p=trialPanel(readyTask());
  assert.deepEqual([...p.c.taskFiles(' 目录\\a.md \r\n目录/a.md\n\n说明.md\n')],['目录/a.md','说明.md']);
  assert.equal(p.c.taskMode({mode:'C',paused:true}),'写入已暂停');
});
test('未声明范围时不代选文件，切换项目后不提交旧票据',async()=>{
  const task=readyTask();task.mode='C';task.tasks[0].files=[];
  const p=trialPanel(task);
  await p.open();await p.press('预览存档');await p.press('核对清单');
  assert.ok(!p.sent.some(r=>r.action==='preview'));
  assert.match(p.c.$('activityNote').textContent,/先勾选/);
  task.tasks[0].files=['说明.md'];
  await p.press('返回');await p.press('预览存档');await p.press('核对清单');
  assert.deepEqual([...p.sent.at(-1).files],['说明.md']);
  p.c.repo={path:'试验项目\\其他目录'};
  await p.press('确认存档');
  assert.ok(!p.sent.some(r=>r.action==='save'));
  assert.match(p.c.$('activityNote').textContent,/项目已切换/);
});

test('只存部分文件会明确显示其余改动，不能重复发送存档',async()=>{
  const data=readyTask();
  const t=data.tasks[0];
  t.commit='beef1234';
  t.saved=['说明.md'];t.remaining=['待确认.md'];
  const p=trialPanel(data);
  await p.open();
  assert.ok(p.find('部分已存') && p.find('待确认.md') && p.find('说明.md'));
  assert.ok(!p.find('确认存档')&&!p.find('预览存档'));
});

test('进度已满时仍独立展示存档、保护、验收和拦截依据',async()=>{
  const data=readyTask();
  const issue={action:'preview',reason:'文件超限',requestId:'q-007',code:'LARGE'};
  Object.assign(data.tasks[0],{progress:100,archive:'blocked',protection:'none',acceptance:'pending',issue});
  data.alerts=[{task:'t1',path:'重要笔记.md',reason:'尚未保护',code:'UNSAVED'}];
  data.events=[{id:19,time:120,task:'t1',kind:'blocked',summary:'预览失败',...issue}];
  const p=trialPanel(data);
  await p.open();
  for(const text of ['100%','已完成','已拦截','未保护','待验收','文件超限','LARGE','请求编号 q-007'])assert.ok(p.find(text),text);
  assert.ok(!p.find('记录验收')&&!p.find('已存档'));
  await p.press('保护提醒 1');
  for(const text of ['重要笔记.md','尚未保护','UNSAVED'])assert.ok(p.find(text),text);
  await p.press('看任务');
  assert.ok(p.find('完善说明'));
  await p.press('本地记录');
  for(const text of ['预览失败','请求编号 q-007','LARGE'])assert.ok(p.find(text),text);
  assert.deepEqual(p.sent.map(r=>r.action),['status']);
});
test('决定保留来源，继续方向只写决定不切换支线或改变权限',async()=>{
  const data=readyTask();
  data.paused=true;
  data.decisions=[{time:100,kind:'alternative',scope:'样式B',source:'suggestion',note:'尝试深色'}];
  const p=trialPanel(data,async(q,s)=>{
    assert.equal(q.action,'decision');s.decisions.push({...q,time:110,source:'user'});return {id:'d-001'};
  });
  await p.open();await p.press('项目决定');
  assert.ok(p.find('待确认建议')&&p.find('保留备选')&&p.find('样式B')&&!p.find('用户记录'));
  await p.press('记录项目决定');
  await p.press('保存决定');
  assert.equal(p.sent.length,1);
  const [scope,note]=p.fields('input');
  scope.value='样式A';note.value='优先考虑浅色';
  p.fields('select')[0].value='continue';
  await p.press('保存决定');
  assert.deepEqual(p.sent.map(q=>q.action),['status','decision','status']);
  const q=p.sent[1];
  assert.ok(q.requestId);assert.equal(q.path,p.c.repo.path);
  assert.deepEqual([q.kind,q.scope,q.note],['continue','样式A','优先考虑浅色']);
  assert.ok(p.find('用户记录')&&p.find('继续方向')&&p.find('写入已暂停'));
});
test('人工验收需选定结论与理由，禁止隐式批准',async()=>{
  const data=readyTask();
  Object.assign(data.tasks[0],{commit:'11aabb22',archive:'saved',protection:'local',acceptance:'pending'});
  const p=trialPanel(data,async(q,s)=>{
    s.tasks[0].acceptance=q.kind==='accept'?'accepted':'rejected';return {id:'d-002'};
  });
  await p.open();
  assert.ok(p.find('本地 Git')&&p.find('待验收')&&!p.find('已验收'));
  await p.press('记录验收');assert.ok(p.find('11aabb22'));
  await p.press('确认记录验收');assert.equal(p.sent.length,1);
  p.fields('select')[0].value='accept';
  await p.press('确认记录验收');assert.equal(p.sent.length,1);
  p.fields('input')[0].value='已复核说明';
  await p.press('确认记录验收');
  assert.deepEqual(p.sent.map(q=>q.action),['status','decision','status']);
  const q=p.sent[1];
  assert.deepEqual([q.kind,q.task,q.scope,q.revision],['accept','t1','main','11aabb22']);assert.ok(q.requestId);
  assert.ok(p.find('已验收')&&p.find('已存档'));
});
test('中断核对只查询，不重复提交，未知结果保持待核实',async()=>{
  const p=trialPanel(readyTask(),async()=>({items:[
    {action:'save',state:'unknown',task:'t1',requestId:'req-01',reason:'没有对应存档'},
    {action:'fork',state:'failed',reason:'未获授权'},
    {action:'save',state:'verified',commit:'feedbeef'}
  ]}));
  await p.open();await p.press('本地记录');await p.press('核对请求结果');
  assert.deepEqual(p.sent.map(q=>q.action),['status','reconcile']);
  assert.ok(!p.sent[1].requestId);
  for(const text of ['请求编号 req-01','结果待核实','未完成','已核实','feedbeef'])assert.ok(p.find(text),text);
  await p.press('看任务');assert.ok(p.find('完善说明'));
});

test('写入被拒后保留请求号，查看本地记录会载入最新原因',async()=>{
  const p=trialPanel(readyTask(),async(q,s)=>{
    s.events=[{kind:'blocked',action:q.action,summary:'预览失败',reason:'文件已变化',code:'CHANGED',requestId:q.requestId}];
    throw Error('文件已变化');
  });
  await p.open();await p.press('预览存档');await p.press('核对清单');
  const id=p.sent[1].requestId;
  assert.ok(id&&p.c.$('activityNote').textContent.includes(id));
  await p.press('本地记录');
  assert.deepEqual(p.sent.map(q=>q.action),['status','preview','status']);
  assert.ok(p.find('CHANGED')&&p.find('文件已变化')&&p.find('请求编号 '+id));
});

/* 1.8 的真实界面函数只接合成目录，不打开系统窗口，也不读取项目文件。 */
function libraryPage(protect) {
  const sent=[],ids=new Map(),files=[{name:'旧稿 v2',path:'工作盘/松林/旧稿 v2',version:'v2',level:'B',modified:500,size:7,evidence:'仅据文件名'}];
  const state={root:'发现样本',roots:['工作盘','旧档盘'],watched:[],scan:{state:'idle',selected:[],warnings:[]},projects:[],notes:[],log:[],suggestions:[],shared:[]};
  function node(tag,cls='',textContent='',parent){
    const n={tag,className:cls,textContent,children:[],value:'',hidden:false,style:{},dataset:{},classList:{add(){},toggle(){}},
      append(x){this.children.push(x)},setAttribute(k,v){this[k]=v},removeAttribute(k){delete this[k]},
      cloneNode(){return node(this.tag)},replaceChildren(){this.children=[]},showModal(){this.open=true},close(){this.open=false;this.onclose?.()},
      querySelector(){},focus(){},select(){},requestSubmit(){this.onsubmit({preventDefault(){}})},scrollIntoView(){}};
    Object.defineProperty(n,'id',{configurable:true,set(k){ids.set(k,n)}});
    parent?.append(n);return n;
  }
  function $(id){if(!ids.has(id))ids.set(id,node('div'));return ids.get(id)}
  const next=()=>new Promise(resolve=>setImmediate(resolve));
  const call=async(cmd,{request:q})=>{
    if(cmd==='protect'&&protect){
      sent.push(q);
      return protect(q);
    }
    assert.equal(cmd,'library');sent.push(q);
    if(q.action==='discover'){
      state.scan={state:'running',visited:1,remaining:3,selected:q.roots,skipped:0};
    }
    if(q.action==='pauseScan')state.scan.state='paused';
    if(q.action==='resumeScan')state.scan.state='running';
    if(q.action==='cancelScan')state.scan.state='idle';
    if(q.action==='watchLibrary')state.watched=q.roots;
    if(q.action==='detail'){
      const project=state.projects.find(x=>x.id===q.project);
      return {project,history:files,notes:[],locations:project.locations.map(path=>({path,evidence:['样本依据'],kind:project.kind}))};
    }
    return JSON.parse(JSON.stringify(state));
  };
  const ctx={$,h:node,call,crypto:require('node:crypto'),window:{addEventListener(){}},document:{querySelector(){},querySelectorAll(){return[]}},
    el:(tag,attr,p)=>node(tag,'','',p),fmt:String,WIN:{},localStorage:{},clearTimeout(){},setTimeout(){},working:false,repo:{}};
  vm.runInNewContext(fs.readFileSync(path.join(__dirname,'../app/ui/protection.js'),'utf8'),ctx);
  vm.runInNewContext(fs.readFileSync(path.join(__dirname,'../app/ui/library.js'),'utf8'),ctx);
  function flat(n){return [n,...n.children.flatMap(flat)]}
  const nodes=()=>['lcHeader','lcNav','lcContent','lcDialog'].flatMap(k=>flat($(k)));
  const button=title=>nodes().find(b=>b.tag==='button'&&(b['aria-label']===title||flat(b).some(c=>c.textContent===title)));
  async function press(title){
    const b=button(title);assert.ok(b,'没找到 '+title);
    assert.ok(!b.disabled,'未启用 '+title);
    await b.onclick();await next();
  }
  function populate(){
    state.projects=[{id:'one',name:'松林',kind:'软件',level:'A',locations:['工作盘/松林','旧档盘/松林'],count:4,git:true,latest:'源码/main.rs',modified:15},
      {id:'two',name:'松林-旧',kind:'文案',level:'B',locations:['旧档盘/其他'],count:10,modified:5},
      {id:'three',name:'松林副本',ignored:true,locations:['工作盘/忽略项'],kind:'文案',count:1,modified:4}];
    state.suggestions=[{left:'one',right:'two',level:'B',reason:'名称相似'}];
    state.scan={state:'done',warnings:[],selected:['工作盘'],visited:3,remaining:0};
  }
  return {ctx,$,state,next,press,nodes,button,sent,populate};
}
test('1.8 首次打开只读列表，开始整理只传勾选的样本，能暂停、续扫和取消',async()=>{
  const ui=libraryPage();await ui.next();assert.deepEqual(ui.sent.map(q=>q.action),['library']);
  const checks=ui.nodes().filter(n=>n.type==='checkbox');
  assert.equal(checks.length,2);checks[1].checked=false;checks[1].onchange();
  await ui.press('开始整理');assert.deepEqual([...ui.sent.at(-1).roots],['工作盘']);
  await ui.press('暂停扫描');await ui.press('继续整理');await ui.press('取消本轮');
  assert.deepEqual(ui.sent.map(q=>q.action),['library','discover','pauseScan','resumeScan','cancelScan']);
  assert.deepEqual(ui.state.watched,[]);
});
test('1.8 项目可按文件线索查找，名称相似不能直接合并，保留已忽略项',async()=>{
  const ui=libraryPage();await ui.next();ui.populate();await ui.press('刷新当前页');await ui.press('查看项目库');
  const input=ui.nodes().find(n=>n.type==='search');
  input.value='MAIN.rs';input.oninput();
  assert.ok(ui.button('松林'));assert.ok(!ui.button('松林-旧'));
  await ui.press('已忽略');assert.ok(ui.button('松林副本'));assert.ok(!ui.button('松林'));
  await ui.press('目录关联');await ui.press('归为同一项目');
  assert.equal(ui.$('lcDialog').open,true);
  assert.ok(!ui.sent.some(q=>q.action==='organize'));
  await ui.press('取消');
});
test('1.8 详情按位置拆分并确认，非 Git 证据不虚构验收',async()=>{
  const ui=libraryPage();await ui.next();ui.populate();await ui.press('刷新当前页');await ui.press('查看项目库');
  await ui.press('松林-旧');assert.ok(ui.nodes().some(n=>n.textContent==='仅据文件名'));
  ui.$('lcDialog').close();
  await ui.press('松林');await ui.press('拆分');assert.ok(!ui.sent.some(q=>q.action==='organize'));
  await ui.press('拆分为独立项目');
  assert.deepEqual(JSON.parse(JSON.stringify(ui.sent.at(-1))),{action:'organize',op:'split',project:'one',location:'工作盘/松林'});
});
test('1.8 复查范围单独保存，选择后不触发即时扫描',async()=>{
  const ui=libraryPage();await ui.next();await ui.press('设置范围');
  const checks=ui.nodes().filter(n=>n.type==='checkbox');
  checks.at(-1).checked=true;checks.at(-1).onchange();await ui.press('保存范围');
  assert.deepEqual(ui.sent.map(q=>q.action),['library','watchLibrary']);
  assert.deepEqual([...ui.state.watched],['旧档盘']);
});

/* 1.9 只测试合成接口返回值。不会调用真实 Tauri、Git 或模拟盘。 */
function backupUI(overrides={}){
  const mib=1024**2;
  const source={id:'one',name:'松林',kind:'软件',state:'stored',policy:'B',used:mib,limit:128*mib,count:1,last:121};
  const canvas={id:'canvas',name:'画布档案与星屿便签',kind:'档案',state:'none',policy:'C',used:0,limit:128*mib,count:0,last:0};
  const snap={id:'v1',project:source.id,name:'松林',logical:2*mib,added:mib,issues:1,count:2,state:'partial',time:122,checked:0,restored:'',policy:'B'};
  const files=[
    {path:'说明.md',role:'文档',required:true,status:'ok',included:true,size:19,via:[],hash:'abc123'},
    {path:'贴图.png',role:'素材',required:true,status:'missing',included:false,size:0,via:['页面.html'],reason:'贴图丢失'},
    {path:'旧稿.log',role:'缓存',required:false,status:'excluded',included:false,size:0,via:[],reason:'跳过缓存'}
  ];
  const plan={ticket:'t1',project:'one',policy:'B',logical:2*mib,added:mib,issues:1,count:2,allowed:false,canSavePartial:true,files};
  const data={root:'示例副本目录',online:true,sameDisk:true,used:3*mib,free:4*1024*mib,total:256*mib,reserve:1024*mib,
    projects:[canvas,source],history:[snap],failures:[]};
  const ui=libraryPage(q=>{
    if(overrides[q.action])return overrides[q.action](q);
    switch(q.action){
      case 'protection':return {...data,project:q.project||'',history:q.project?data.history.filter(s=>s.project===q.project):data.history};
      case 'configureBackup':return {...data,project:q.project};
      case 'planBackup':return {...plan};
      case 'backup':return {snapshot:'v1',count:2,reused:true,added:0};
      case 'verifyBackup':return {count:2,checked:130};
      case 'backupDetail':return {...snap,files};
      case 'restoreBackup':return {count:2,path:'新目录/试用-01'};
      case 'showRecovery':return true;
      default:throw Error('无法识别的测试动作');
    }
  });
  async function home(){
    await ui.next();
    await ui.press('备份与恢复');
  }
  async function choose(){
    await home();
    await ui.press('松林');
  }
  return {...ui,data,source,canvas,snap,plan,files,choose,home,has:t=>ui.nodes().some(v=>String(v.textContent).includes(t))};
}
test('1.9 未扫描时也能查看画布档案与历史，显示同盘提醒且不写入',async()=>{
  const ui=backupUI();await ui.home();
  assert.ok(ui.button('画布档案与星屿便签')&&ui.button('前往整理'));
  assert.ok(ui.has('同一块物理盘'));
  await ui.press('历史版本');await ui.press('查看明细');
  assert.ok(ui.has('SHA-256 · abc123')&&ui.has('贴图丢失')&&ui.has('引用来源 · 页面.html'));
  assert.deepEqual(ui.sent.map(r=>r.action),['library','protection','backupDetail']);
  assert.equal(ui.sent.at(-1).snapshot,'v1');
});
test('1.9 从详情进入备份中心，预选真实项目编号而不是名称',async()=>{
  const ui=backupUI();await ui.next();ui.populate();await ui.press('刷新当前页');await ui.press('查看项目库');
  await ui.press('松林');
  const b=ui.nodes().find(v=>v.tag==='button'&&v.children.some(w=>w.textContent==='备份与恢复')&&!v.className.includes('lc-navbtn'));
  assert.ok(b);b.onclick();await ui.next();
  assert.equal(ui.sent.at(-1).project,'one');assert.ok(ui.button('预览备份'));
  assert.ok(!ui.$('lcDialog').open);
});
test('1.9 标准和完整保护的预算按 MiB 转字节，拒绝越界与小数',async()=>{
  const ui=backupUI();await ui.choose();
  for(const n of [['1','2','0'],['1.5','1','0'],['0','0','0'],['1','1','-1'],['1','1',''],['1048577','1','0']])
    assert.throws(()=>ui.ctx.protectionBudget(...n));
  await ui.press('保护设置');
  const input=ui.nodes().filter(n=>n.type==='number');assert.equal(input.length,3);
  input.forEach((e,i)=>e.value=['128','96','0'][i]);
  ui.nodes().find(n=>n['aria-label']==='本项目保护策略').value='C';
  await ui.press('保存设置');
  assert.deepEqual(JSON.parse(JSON.stringify(ui.sent.at(-1))),{action:'configureBackup',project:'one',policy:'C',total:128*1024**2,limit:96*1024**2,reserve:0});
});
test('1.9 预览只展示文件，缺件明确提示，确认时只发一次原票据',async()=>{
  let resolve;
  const ui=backupUI({backup:()=>new Promise(done=>{resolve=done})});await ui.choose();
  await ui.press('预览备份');
  assert.equal(ui.sent.at(-1).action,'planBackup');
  assert.ok(ui.has('贴图丢失')&&ui.has('跳过缓存')&&ui.has('仅能保护'));
  const b=ui.button('保留可用文件');const pending=b.onclick();await b.onclick();
  const writes=ui.sent.filter(x=>x.action==='backup');
  assert.equal(writes.length,1);
  assert.equal(writes[0].allowPartial,true);assert.equal(writes[0].ticket,'t1');assert.equal(writes[0].project,'one');
  assert.ok(writes[0].requestId);assert.ok(!('path' in writes[0]));
  resolve({snapshot:'v1',count:2,reused:true,added:0});await pending;
  assert.match(ui.$('lcNote').textContent,/复用.*0 B.*1 项/);
});
test('1.9 预算不足、预览过期或离线均不能直接提交，损坏版本只允许重校验',async()=>{
  const ui=backupUI();await ui.choose();
  ui.plan.allowed=false;ui.plan.canSavePartial=false;ui.plan.reason='本项目额度不足';await ui.press('预览备份');
  assert.ok(ui.button('保留可用文件').disabled&&ui.has('额度不足'));
  await ui.press('关闭');ui.plan.project='another';await ui.press('预览备份');
  assert.match(ui.$('lcNote').textContent,/不符/);
  assert.ok(!ui.sent.some(s=>s.action==='backup'));
  const offline=backupUI();offline.data.online=false;await offline.choose();
  for(const text of ['预览备份','校验副本','恢复到新目录'])assert.ok(offline.button(text).disabled);
  assert.ok(offline.has('备份库暂不可用'));
  const broken=backupUI();broken.snap.state='damaged';await broken.choose();
  assert.ok(broken.button('恢复到新目录').disabled&&!broken.button('校验副本').disabled);
});
test('1.9 恢复按历史版本二次确认，无源项目也只能导出至新目录',async()=>{
  const ui=backupUI();ui.data.projects=[];await ui.home();await ui.press('历史版本');
  await ui.press('校验副本');
  assert.match(ui.$('lcNote').textContent,/2 个文件.*1 项/);
  await ui.press('恢复到新目录');
  assert.ok(ui.has('不覆盖原件')&&ui.has('只能恢复这份备份内'));
  assert.ok(!ui.sent.some(s=>s.action==='restoreBackup'));
  await ui.press('确认恢复');
  const q=ui.sent.find(s=>s.action==='restoreBackup');
  assert.ok(q.requestId&&q.snapshot==='v1'&& !('path' in q)&& !('project' in q));
  assert.ok(ui.has('新目录/试用-01')&&ui.has('尚未用制作软件'));
  await ui.press('打开恢复目录');assert.equal(ui.sent.at(-1).action,'showRecovery');
});
test('1.9 存档中断只提示核对现场，不重试，也不声称备份成功',async()=>{
  const ui=backupUI({backup:()=>{throw Error('目标盘离线')}});ui.plan.issues=0;
  await ui.choose();await ui.press('预览备份');await ui.press('确认备份');
  assert.equal(ui.sent.filter(e=>e.action==='backup').length,1);
  assert.match(ui.$('lcNote').textContent,/目标盘离线.*核对历史版本/);
  assert.ok(!ui.$('lcDialog').open);
});

test('1.9 画布档案不承诺未存草稿，备份用量和项目用量分别显示',async()=>{
  const ui=backupUI();ui.plan.policy='C';ui.plan.project='canvas';ui.plan.added=0;ui.plan.projectAdded=1024;
  await ui.home();await ui.press('画布档案与星屿便签');
  assert.ok(ui.has('未存草稿和真实项目不在范围内'));
  await ui.press('预览备份');
  assert.ok(ui.has('本项目新增用量')&&ui.has('1 KiB')&&ui.has('0 B'));
  assert.equal(ui.sent.at(-1).project,'canvas');
});
test('1.9 同名项目和历史版本按实际位置与编号区分',async()=>{
  const ui=backupUI();ui.data.projects.push({...ui.source,id:'other'});ui.source.kind='历史项目';
  await ui.home();
  assert.ok(ui.button('松林 · one')&&ui.button('松林 · other'));
  await ui.press('松林 · one');
  assert.ok(!ui.button('预览备份')&&ui.button('恢复到新目录'));
});
