'use strict';
const test=require('node:test'),assert=require('node:assert/strict');
const {organizeProjects,projectLabels}=require('../app/ui/organize.js');
const {managerPending,managerRecords,collect,handoff}=require('../app/ui/manager.js');
const project=(id,location,extra={})=>({id,name:location.split('/').at(-1),locations:[location],...extra});
const main=project('main','盘/软件',{git:true,locations:['盘/软件','盘/试验/移动版']});
const other=project('other','盘/软件/子仓',{git:true});
const app=project('app','盘/软件/app');
const docs=project('doc','盘/试验/移动版/docs');
test('只收在最近的已核实仓库下，工作树共享父卡，嵌套仓与名称前缀不混淆',()=>{
  const rows=[main,other,app,docs,project('s','盘/软件/子仓/app'),project('x','盘/软件2/app'),project('y','旧盘/软件/app')];
  const before=JSON.stringify(rows);
  const layout=organizeProjects(rows);
  assert.deepEqual([...layout.parent],[['app','main'],['doc','main'],['s','other']]);
  assert.deepEqual(layout.children.get('main'),[app,docs]);
  assert.equal(JSON.stringify(rows),before);
  assert.equal(organizeProjects(rows,{other:{archived:true}}).parent.has('s'),false);
});
test('手动归属、独立选择、收藏、置顶与风险项目保持可见，不篡改偏好',()=>{
  for(const flag of ['locked','ignored','missing','hasMissingRefs']){
    assert.equal(organizeProjects([main,{...app,[flag]:true}]).parent.size,0);
  }
  for(const flag of ['pin','favorite','standalone','archived','experiment']){
    const pref={app:{[flag]:true}};
    assert.equal(organizeProjects([main,app],pref).parent.size,0);
    assert.equal(pref.app[flag],true);
  }
  const split={...app,locations:['盘/软件/app','另一个盘/app']};
  assert.equal(organizeProjects([main,split]).parent.size,0);
  assert.equal(organizeProjects([main,app,{...main,id:'copy'}]).parent.size,0);
  assert.equal(organizeProjects([{...main,level:'C'},app]).parent.size,0)
});
test('同名项目显示最短可辨识的上级路径，不依赖扫描顺序',()=>{
  const list=['东区/页面','西区/页面','其他'].map((name,i)=>project('p'+i,'盘/'+name+'/app'));
  const labels=projectLabels(list);
  assert.equal(labels.get('p0'),'app · 东区/页面');
  assert.equal(labels.get('p1'),'app · 西区/页面');
  assert.equal(labels.get('p2'),'app · 其他');
  assert.deepEqual(projectLabels(list.reverse()),labels);
});
test('已处理与一般提醒只进记录，普通停止不占用待确认',()=>{
  const data={projects:[main,app],tasks:[{id:'regular',state:'ask',project:'main'}],
    alerts:[{project:'main',task:'edit',path:'文.md',code:'CONTENT_CHANGED',needsChoice:false},
      {project:'main',task:'edit',path:'另.md',code:'PARTIAL'}],
    notes:[{project:'app',source:'suggestion',note:'核对名称'}],
    backups:[{id:'main',state:'partial',issues:6}],
    suggestions:[{left:'main',right:'app'}]};
  assert.equal(managerPending(data).length,0);
  assert.equal(managerRecords(data).length,5);
  assert.ok(!handoff(data,main).split('## 剩余事项')[1].split('##')[0].includes('同一'));
});
test('相同任务多份文件只需一个决定，保留全部证据并按工作树区分',()=>{
  const data={projects:[main],alerts:[]};
  for(const path of ['目录甲/相同','目录乙/相同'])for(let i=0;i<125;i++){
    data.alerts.push({worktreePath:path,worktree:'相同',project:'main',task:'id',path:'稿'+i+'.txt',code:'CONTENT_CHANGED',needsChoice:true})
  }
  assert.equal(managerPending(data).length,2);
  assert.equal(managerPending(data)[0].evidence.files.length,125);
  const muted=collect(data)[0].token;
  data.alerts.reverse();
  assert.equal(collect(data)[1].token,muted);
  data.alerts.pop();assert.notEqual(collect(data)[1].token,muted)
});
test('中断结果优先于同任务普通变动，真实提问、校验失败均单独显示',()=>{
  const waiting={project:'main',state:'ask',id:'a',worktreePath:'盘/软件',question:'采用哪一份？'};
  const data={projects:[main],backups:[{id:'main',state:'damaged'}],tasks:[waiting],waiting:[waiting],
    alerts:[{project:'main',task:'b',worktreePath:'盘/软件',code:'CONTENT_CHANGED',needsChoice:true,path:'文件'}],
    uncertain:[{project:'main',worktreePath:'盘/软件',requestId:'r',task:'b',code:'UNCERTAIN',files:['文件']}]};
  assert.deepEqual(managerPending(data).map(i=>i.title),['选择可用的恢复副本','核对中断的写入','任务正在等待答复']);
  assert.equal(managerRecords(data).length,0);
  assert.equal(managerPending(data).at(-1).reason,waiting.question)
});
