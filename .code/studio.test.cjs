'use strict';
const {test}=require('node:test'),assert=require('node:assert/strict'),vm=require('node:vm');
const src=require('node:fs').readFileSync(require('node:path').join(__dirname,'../app/ui/studio.js'),'utf8');
async function screen(){
  const nodes={},state={settings:{quiet:true},choices:{},checked:0,markCounts:{p:1}},sent=[];
  const myProjects={log:[],notes:[],suggestions:[],projects:[
    ['p','临海','建筑','工作盘/南岸展厅'],['q','蓝天','软件','工作盘/临摹工具'],['r','隐藏','视频','下载区/项目']
  ].map(([id,name,kind,path],i)=>({id,name,kind,locations:[path],modified:30-i,ignored:i===2}))};
  function h(tag,cls,text,parent){
    const item={tag,cls,text,dataset:{},children:[],classList:{add(){},remove(){}},style:{setProperty(){}},addEventListener(){},
      replaceChildren(...children){this.children=children},before(){},remove(){},setAttribute(k,v){this[k]=v},
      querySelector(){return top},close(){this.open=false}};
    Object.defineProperty(item,'id',{set:id=>nodes[id]=item});
    parent?.children.push(item);return item
  }
  const $=id=>nodes[id]??=h('div'),top=h('div');
  const box=(p,cls)=>h('div',cls,null,p);
  const btn=(p,label,onclick,icon,cls)=>Object.assign(h('button',cls,label,p),{onclick});
  const call=async(cmd,args)=>{
    if(cmd==='preview_bytes')throw Error('没有封面，用图标');
    const r=args.request;sent.push(r.action);
    switch(r.action){
      case 'studioOverview':return state;
      case 'seedGraph':return null;
      case 'protection':return {projects:[],history:[],failures:[]};
      case 'preferences':return r;
      case 'projects':return {paths:[]};
      case 'historyIndex':return {p:[{name:'历史',path:'位置',modified:10}]};
      case 'library':return myProjects;
      case 'inspected':return 42;
      case 'reviewMarks':return [{id:'one',shot:'S02',time:5.5,state:'open',source:'suggestion',note:'位置',updated:10}];
      default:throw Error(r.action)
    }
  };
  const shell={host:h('div'),cmp:h('div'),page:h('div'),header:h('div'),content:h('div'),nav:h('div'),dialog:h('dialog'),
    ib:(p,label,key,fn)=>btn(p,label,fn),ico(){},btn,box,choice:(p,label,items,v,f)=>Object.assign(h('select','',label,p),{f}),
    clear(){},modal(){shell.dialog.replaceChildren();return shell.dialog},go(tab){app.render(tab)},data:()=>myProjects};
  shell.cmp.hidden=true;
  let mgr;
  const panel=()=>({close(){}});
  const c={call,h,$,createWorkspaceNav:({nav,go})=>{
    const pending=btn(nav,'待确认',()=>go('pending'));
    btn(nav,'试验区',()=>go('lab'));
    return {pending,hide(){},draw(){},highlight(){}}
  },localStorage:{},setTimeout,clearTimeout,libraryFileType:()=>'',libraryTime:String,
    createRoutes:panel,createCompare:panel,createManager:m=>{mgr=m;return panel()},managerPending:()=>[]};
  vm.runInNewContext(src,c);
  const app=c.createStudio(shell);
  await app.hydrate(myProjects);app.render('library');
  const walk=p=>[p,...p.children.flatMap(walk)];
  const list=()=>[shell.host,shell.dialog,shell.nav].flatMap(walk);
  const click=label=>list().find(e=>e.text===label).onclick();
  const rows=()=>list().filter(e=>e.cls==='ws-open').map(e=>e['aria-label']);
  return {shell,click,rows,list,app,sent,$,mgr}
}
test('首页按更新时间排列，忽略项目不展示；状态、搜索、列表切换复用同一批卡片',async()=>{
  const {rows,list,$,click}=await screen();
  assert.deepEqual(rows(),['打开项目 临海','打开项目 蓝天']);
  const search=$('wsSearch');search.value='临摹';search.oninput();assert.deepEqual(rows(),['打开项目 蓝天']);
  search.value='';search.oninput();list().find(x=>x.text==='筛选项目状态').f('待确认');
  await click('列表视图');assert.deepEqual(rows(),['打开项目 临海']);
});
test('收藏和试验区可往返，不修改模拟项目文件',async()=>{
  const {rows,click,sent}=await screen();
  await click('临海 更多');await click('加入收藏');await click('已收藏');
  assert.deepEqual(rows(),['打开项目 临海']);
  await click('全部项目');await click('蓝天 更多');await click('移到试验区');assert.deepEqual(rows(),['打开项目 临海']);
  await click('试验区');assert.deepEqual(rows(),['打开项目 蓝天']);
  assert.equal(sent.filter(s=>s==='preferences').length,2);
  assert.ok(!sent.includes('organize'));
});
test('本地检查批量读取历史与工具建议，普通打开不登记巡检成功',async()=>{
  const {mgr,sent}=await screen();
  const d=await mgr.getData();
  assert.equal(d.projects[0].versions[0].title,'历史');
  assert.equal(d.notes.length,0);
  assert.equal(d.marks[0].shot,'S02');
  assert.equal(d.marks[0].time,5.5);
  assert.equal(d.marks[0].project,'p');
  assert.equal(d.marks[0].state,'open');
  assert.equal(d.marks[0].source,'suggestion');
  assert.equal(sent.includes('inspected'),false);
  assert.equal((await mgr.check()).checked,42);
  assert.equal(sent.filter(k=>k==='historyIndex').length,2);assert.ok(!sent.includes('detail'));
});
