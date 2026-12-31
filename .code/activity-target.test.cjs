'use strict';
const {test}=require('node:test');
const assert=require('node:assert/strict');
const {readFileSync}=require('node:fs'),{join}=require('node:path'),vm=require('node:vm');
const source=readFileSync(join(__dirname,'../app/ui/activity.js'),'utf8');
const main='试验项目\\星屿便签',side='试验项目\\试-Dot-按时间';
const all=e=>[e,...e.children.flatMap(all)];
function panel(){
  const ids=new Map(),sent=[],revealed=[],inserts=[];
  let onRead;
  const document={querySelector(){return null}};
  function h(tag,cls,textContent,parent){
    const e={tag,cls,children:[],dataset:{},textContent,isConnected:true,
      setAttribute(k,v){this[k]=v},removeAttribute(k){delete this[k]},
      querySelector(s){return all(this).find(n=>s==='[aria-current=true]'?n['aria-current']==='true':s==='.ac-form'?n.tag==='form':'focus' in n.dataset)},
      contains(t){return all(this).includes(t)},replaceChildren(){this.children=[]},scrollIntoView(){},
      before(n){inserts.push(n)},showModal(){throw Error('任务页不能弹窗')},
      focus(){document.activeElement=this}
    };
    parent?.children.push(e);return e;
  }
  function $(id){if(!ids.has(id))ids.set(id,h('div'));return ids.get(id)}
  const target=h('button');target.focus();
  const newer={id:'newer',title:'另一项',state:'done',commit:'55555555',updated:200,files:['其它.md']};
  const t={id:'target',title:'按时间排序',state:'done',commit:'744edd7e',updated:100,files:['说明.md']};
  const tasks=[newer,t];
  const catalog={paths:[side,main]};
  const call=async(name,params)=>{
    if(name==='show'){revealed.push(params.path);return}
    const q=params.request;
    assert.equal(name,'activity');sent.push(q);
    if(q.action==='projects')return catalog;
    if(['status','refresh'].includes(q.action)){
      if(onRead)await onRead();
      return {mode:'B',branch:q.path===side?'按时间':'main',tasks:q.path===side?tasks:[],events:[],dirty:[]};
    }
    if(q.action==='pause')return {};
    if(q.action==='reconcile')return {items:[]};
    throw Error(q.action);
  };
  const ctx={repo:{path:main},working:false,document,call,$,h,crypto:require('node:crypto'),addEventListener(){},
    go2(text,fn,p){const b=h('button','',text,p);b.onclick=fn;return b},
    scan:async()=>assert.fail('不应刷新隐藏的 Git 画布')
  };
  vm.runInNewContext(source+'\nthis.pane=taskPane;',ctx);
  const find=label=>[...all($('activityBody')),...all($('activityTools')),...all($('activityNote'))].find(n=>n.textContent===label);
  const tree=inserts[0].children.find(n=>n.tag==='select');
  async function click(label){
    const e=find(label);assert.ok(e,'未找到 '+label);await e.onclick();
    await new Promise(resolve=>setImmediate(resolve));
  }
  return {ctx,$,find,click,sent,revealed,catalog,document,target,tree,tasks,open:ctx.openCanvasActivity,pane:ctx.pane,stall:fn=>{onRead=fn}};
}

test('从项目库按工作树和任务定位，刷新后仍为原任务，关闭回到原控件',async()=>{
  const p=panel();let closed=0;
  await p.open(side,'target',{onClose:()=>closed++});
  assert.deepEqual(p.sent.map(q=>q.action),['projects','status']);
  assert.equal(p.sent[1].path,side);
  assert.ok(p.find('744edd7e'));
  assert.equal(p.find('55555555'),undefined);
  assert.equal(p.ctx.repo.path,main);
  await p.$('bRefreshActivity').onclick();
  assert.equal(p.sent.at(-1).action,'refresh');
  assert.equal(p.sent.at(-1).path,side);
  assert.ok(p.find('744edd7e'));
  p.$('bCloseActivity').onclick();
  assert.equal(closed,1);
  assert.equal(p.document.activeElement,p.target);
});
test('无指定目录仅选练习主工作树；可从设置直接进入存档设置',async()=>{
  const p=panel();
  await p.open(null,null,{tab:'options'});
  assert.equal(p.sent[1].path,main);
  assert.ok(p.find('启用统一执行'));
  assert.equal(p.pane.leave(),true);
  p.catalog.paths=[side];
  await p.open();
  assert.match(p.$('activityNote').textContent,/工作树/);
  assert.equal(p.sent.at(-1).action,'projects');
});
test('空库模式不默认选仓，同名结果用上级目录区分，选中后仍打开存档设置',async()=>{
  const p=panel();p.ctx.canvasPortable=true;
  p.catalog.paths=['北区\\作品','南区\\作品'];
  await p.open(null,null,{tab:'options'});
  assert.equal(p.pane.path(),null);assert.equal(p.tree.value,'');
  assert.ok(p.find('北区 / 作品')&&p.find('南区 / 作品'));
  assert.deepEqual(p.sent.map(q=>q.action),['projects']);
  const input=all(p.$('activityBody')).find(e=>e.type==='search');
  input.value='南区';input.oninput();assert.ok(!p.find('北区 / 作品'));
  await all(p.$('activityBody')).find(e=>e.cls==='ac-pick').onclick();
  assert.equal(p.pane.path(),'南区\\作品');
  assert.equal(p.sent.at(-1).path,'南区\\作品');
  assert.equal(p.pane.snapshot().tab,'options');
});
test('未知路径、空串、错误任务均提示并且不展示其它任务或写入入口',async()=>{
  for(const path of ['其它盘\\星屿便签','',side]){
    const p=panel();
    await p.open(path,'unknown');
    assert.match(p.$('activityNote').textContent,/工作树/);
    assert.equal(p.sent.at(-1).action,path===side?'status':'projects');
    assert.equal(p.$('activityBody').children.length,0);
    assert.equal(p.$('activityTools').children.length,0);
  }
});
test('打开文件、核对请求和手动操作均使用任务所属工作树，树离线后拒绝写入',async()=>{
  const p=panel();
  await p.open(side,'target');
  await p.click('改动 0');await p.click('打开试验目录');
  assert.deepEqual(p.revealed,[side]);
  await p.click('本地记录');await p.click('核对请求结果');
  assert.equal(p.sent.at(-1).action,'reconcile');
  await p.click('只读建议');await p.click('暂停任务写入');
  assert.ok(p.sent.some(q=>q.action==='pause'));
  p.catalog.paths=[main];
  await p.click('暂停任务写入');
  assert.match(p.$('activityNote').textContent,/离线/);
  await p.click('改动 0');await p.click('打开试验目录');
  assert.deepEqual(p.revealed,[side]);
  assert.equal(p.sent.filter(q=>q.action==='pause').length,1);
  assert.ok(p.sent.every(q=>q.action==='projects'||q.path===side));
});
test('定位成果把提交和目录交还原画布，不以隐藏画布的主仓查找',async()=>{
  const p=panel();let receipt;
  await p.open(side,'target',{locate:(hash,path)=>{
    receipt={hash,path};
    assert.deepEqual({...p.pane.snapshot()},{tree:side,taskId:'target',tab:'tasks'});
    assert.ok(p.pane.leave());
  }});
  await p.click('定位到画布');
  assert.equal(p.$('activity').hidden,true);
  assert.deepEqual(receipt,{hash:'744edd7e',path:side});
});

test('工作树选择在任务页内生效，切回主工作树不会误选上一棵树里的任务',async()=>{
  const p=panel();
  let closed=false;
  await p.open(side,'target',{onClose:()=>{closed=true}});
  assert.equal(p.$('activity').hidden,false);
  assert.equal(p.tree.value,side);
  assert.deepEqual(p.tree.children.map(option=>option.value),[side,main]);
  p.tree.value=main;await p.tree.onchange();
  assert.equal(p.sent.at(-1).path,main);
  assert.equal(p.pane.path(),main);
  assert.ok(p.find('此工作树尚未登记任务。'));
  assert.deepEqual({...p.pane.snapshot()},{tree:main,taskId:null,tab:'tasks'});
  assert.equal(p.find('按时间排序'),undefined);
  assert.equal(p.pane.leave(),true);
  assert.equal(p.$('activity').hidden,true);
  assert.equal(p.pane.path(),null);
  assert.equal(closed,false);
  assert.equal(p.sent.some(e=>['switch','fork','start'].includes(e.action)),false)
});
test('刷新、标签、换树和离开都不能无声清除草稿',async()=>{
  const p=panel();
  await p.open(side);
  await p.click('＋ 登记任务');
  const form=all(p.$('activityBody')).find(n=>n.tag==='form');
  const field=all(form).find(n=>n.tag==='input');
  field.value='草稿未保存';
  const files=all(form).find(n=>n.tag==='textarea');
  files.matches=()=>true;files.value='资料.md';files.focus();
  form.oninput({target:files});
  const count=p.sent.length;
  assert.equal(p.pane.leave(),false);
  assert.ok(p.find('继续编辑'));
  await p.click('继续编辑');
  assert.equal(p.document.activeElement,files);
  await p.$('bRefreshActivity').onclick();
  await p.click('改动 0');
  p.tree.value=main;await p.tree.onchange();
  assert.equal(p.tree.value,side);
  assert.equal(p.pane.path(),side);
  assert.equal(p.sent.length,count);
  assert.ok(all(p.$('activityBody')).includes(field));
  assert.equal(field.value,'草稿未保存');
  await p.click('放弃本次填写');
  assert.ok(p.find('＋ 登记任务'));
  assert.equal(p.pane.leave(),true);
  assert.equal(p.sent.length,count)
});
test('检查进行时面板不会提前离开，也不递归触发外层关闭',async()=>{
  const p=panel();let release,closed=0;
  p.stall(()=>new Promise(resolve=>{release=resolve}));
  const opening=p.open(side,'target',{onClose:()=>closed++});
  await new Promise(resolve=>setImmediate(resolve));
  assert.equal(p.pane.busy(),true);
  assert.equal(p.tree.disabled,true);
  assert.equal(p.pane.leave(),false);
  p.$('bCloseActivity').onclick();
  assert.equal(closed,0);
  release();await opening;
  assert.equal(p.pane.busy(),false);
  assert.equal(p.tree.disabled,false);
  assert.equal(p.pane.leave(),true);
  assert.equal(closed,0);
});
test('工作树离线时可重新选择明确存在的目录，既不展示旧任务也不自动回主线',async()=>{
  const p=panel();
  await p.open(side,'target');
  p.catalog.paths=[main];
  p.tree.value='不存在的目录';await p.tree.onchange();
  assert.equal(p.sent.at(-1).path,side);
  p.tree.value=main;await p.tree.onchange();
  assert.equal(p.pane.path(),main);
  assert.ok(p.find('此工作树尚未登记任务。'));
  p.tree.value=side;await p.tree.onchange();
  assert.equal(p.tree.value,main);
  assert.equal(p.sent.at(-1).path,main)
});

test('搜索长列表时详情跟随可见任务，空结果不再保留原任务操作',async()=>{
  const p=panel();
  for(let i=0;i<7;i++)p.tasks.push({title:'候选 '+i,id:'item-'+i,files:[],state:'run'});
  await p.open(side,'target');
  const search=all(p.$('activityBody')).find(n=>n.type==='search');
  assert.ok(search&&p.find('744edd7e'));
  search.value='newer';search.oninput();
  assert.ok(p.find('55555555'));
  assert.equal(p.find('744edd7e'),undefined);
  search.value='未匹配的名称';search.oninput();
  assert.equal(p.find('记录验收'),undefined);
  assert.equal(p.find('完成任务'),undefined);
  search.value='item-2';search.oninput();
  assert.ok(p.find('完成任务'));
  assert.equal(p.sent.length,2)
});
test('仅在刷新和实际写入完成后通知外层更新徽标',async()=>{
  let count=0;
  const p=panel();
  await p.open(side,null,{onUpdated:()=>count++});
  assert.equal(count,0);
  await p.$('bRefreshActivity').onclick();
  assert.equal(count,1);
  await p.click('只读建议');await p.click('暂停任务写入');
  assert.equal(count,2);
  assert.equal(p.pane.leave(),true);
  assert.equal(count,2)
});
