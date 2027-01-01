'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const {createManager,collect,managerPending,managerRecords,history,filterEvents,unionSeconds,stats,handoff}=require('../app/ui/manager.js');

function fixture(){
  return {
    projects:[
      {id:'film',name:'模拟影片',kind:'视频',demo:true,locations:['工作盘/演练'],status:'暂停',protectedText:'工程未完整备份',current:'b03',cover:'demo.jpg',
        versions:[{id:'b03',title:'交评',version:'B03',branch:'试-模拟-方案',time:1710000000,ai:'Codex',files:[{path:'交接单.md'}]},
          {id:'later',title:'试验版',time:1710006040,ai:'Dot'}]},
      {id:'art',name:'角色',status:'已交付'},{id:'loose',name:'待归档'},
    ],
    tasks:[{id:'a',title:'一个任务',ai:'Codex',project:'film',state:'done',commit:'8ae1042',created:1710000001,intervals:[{start:100,end:160,state:'run'},{start:170,end:180,state:'ask'}]},
      {id:'b',title:'同时工作',ai:'Dot',project:'film',created:1710000082,intervals:[{start:120,end:170,state:'run'}]}],
    events:[
      {id:4,time:1710000024,kind:'save',task:'a',summary:'建立存档'},
      {id:3,time:1710000023,kind:'blocked',summary:'历史拒绝',code:'REVIEW_REQUIRED',project:'film',task:'a'},
      {id:2,time:1710000012,kind:'progress',summary:'仅进度'},
      {id:1,time:1710000003,kind:'file',summary:'缓存更新'}],
    suggestions:[{left:'art',right:'loose',reason:'来源相似'}],
    notes:[{project:'film',note:'已批准的方向',source:'user',time:1710000027}],
    decisions:[{project:'film',kind:'hold',note:'建议暂停',scope:'版本',source:'suggestion',time:1710000021}],
    alerts:[{project:'film',code:'DRAFT',task:'a',path:'草稿'}, {code:'TOO_LARGE',task:'b',path:'测试'}],
    backups:[{id:'film',state:'none'}],
    settings:{time:'20:15',quiet:true},checked:0
  };
}
test('历史拒绝、草稿和普通进度都不会自动成为待办',()=>{
  const d=fixture();
  assert.deepEqual(managerPending(d),[]);
  assert.deepEqual(managerRecords(d).map(x=>x.action),['protect','review','tasks']);
  d.backups[0].state='verified';
  d.suggestions=[];d.decisions.push({project:'film',scope:'版本',note:'我已处理',source:'user',time:1710000050});
  assert.equal(managerPending(d).length,0);
  d.alerts.push(...['主题.md','主题.md','章节.md'].map(path=>({project:'film',task:'a',code:'CONTENT_CHANGED',path,needsChoice:true})));
  assert.equal(managerPending(d)[0].evidence.files.length,2);
  assert.equal(managerPending(d).length,1);
});
test('同名不同位置不误归组，已隐藏项目不参与提醒',()=>{
  const d=fixture();
  d.projects[2].name=d.projects[1].name;
  assert.equal(managerRecords(d).filter(t=>t.action==='review').length,1);
  d.projects[2].ignored=true;
  assert.equal(managerRecords(d).filter(t=>t.action==='review').length,0);
});
test('跨项目历史可按项目、操作、AI 与路径查询，历史拒绝不会关联后续成功提交',()=>{
  const events=history(fixture());
  assert.equal(events[0].summary,'试验版');
  assert.equal(filterEvents(events,'film','version','交接单').length,1);
  assert.equal(filterEvents(events,'film','save','codex')[0].commit,'8ae1042');
  assert.equal(filterEvents(events,'art','save','codex').length,0);
  assert.ok(!filterEvents(events,'film','blocked','历史拒绝')[0].commit);
  assert.ok(!events.some(t=>t.kind==='file'||t.kind==='progress'));
});
test('并行时长取并集，等待和用量未知分开',()=>{
  assert.equal(unionSeconds([[100,160],[105,110],[50,120],[200,220],[120,125]]),130);
  const d=fixture(),s=stats(d,d.projects[0]);
  assert.equal(s.elapsed,70);assert.equal(s.wait,10);
  assert.deepEqual(s.toolTimes,[['Codex',60],['Dot',50]]);
  assert.equal(stats({tasks:[{project:'film',created:10,updated:20}]},d.projects[0]).elapsed,null);
});
test('交接沿用实际起点，建议不算用户确认，暂停不自动解除',()=>{
  const d=fixture();
  const body=handoff(d,d.projects[0]);
  assert.match(body,/B03/);assert.match(body,/已暂停或搁置/);assert.match(body,/已批准的方向/);
  assert.ok(!body.split('## 剩余事项')[0].includes('建议暂停'));
  assert.ok(!body.includes('继续起点　试验版'));
});
function fakeUI(data=fixture()){
  class El{
    constructor(tag){this.tag=tag;this.children=[];this.attributes={};this.textContent='';this.className='';}
    get childNodes(){return this.children}
    setAttribute(k,v){this.attributes[k]=v}
    append(...nodes){for(const n of nodes){this.children.push(n);n.parent=this}}
    replaceChildren(...nodes){this.children=[];this.append(...nodes)}
    showModal(){this.open=true}
    close(){this.open=false}
    checkValidity(){return true}
    remove(){if(this.parent)this.parent.children=this.parent.children.filter(n=>n!==this)}
  }
  global.document={createElement:s=>new El(s),createElementNS:(_,s)=>new El(s)};
  const storage=new Map();
  global.localStorage={getItem:k=>storage.get(k),setItem:(k,v)=>storage.set(k,v)};
  const host=new El('host'),actions=[];
  const ctx={host,getData:async()=>data,notify:s=>actions.push(['notify',s]),
    saveSettings:async s=>{actions.push(['prefs',s]);return s},
    check:async()=>{actions.push(['check']);return {...data,checked:1710000010}},
    archive:p=>actions.push(['archive',p.id]),protect:p=>actions.push(['protect',p.id]),
    go:(tab,p)=>actions.push(['go',tab,p?.id]),route:(p,id)=>actions.push(['route',p.id,id]),
    exportHandoff:async(id,txt)=>{actions.push(['export',id,txt]);return '本机摘要.md'}};
  const all=p=>[p,...p.children.flatMap(all)],nodes=()=>all(host);
  const has=s=>nodes().some(v=>v.textContent.includes(s));
  const press=async s=>{
    const b=nodes().find(v=>v.tag==='button'&&(v.attributes['aria-label']===s||all(v).some(c=>c.textContent===s)));
    assert.ok(b,'按钮不可用 '+s);return b.onclick()
  };
  return{ui:createManager(ctx),actions,nodes,has,press,ctx,data,storage};
}
test('Dot 页仅执行本地核对，偏好不能伪装成已建立的云端计划',async()=>{
  const s=fakeUI();s.data.backups[0].state='damaged';
  await s.ui.open('dot');
  assert.ok(s.has('云端计划未核实')&&s.has('本机尚未巡检'));
  await s.press('巡检设置');assert.ok(s.has('不会建立定时任务'));
  await s.press('保存本机偏好');assert.deepEqual(s.actions[0],['prefs',{time:'20:15',quiet:true}]);
  await s.press('立即巡检');assert.equal(s.actions.filter(a=>a[0]==='check').length,1);
  assert.ok(s.has('本机检查')&&s.has('云端计划未核实'));
  await s.press('查看备份');assert.deepEqual(s.actions.at(-1),['protect','film']);
  await s.press('查看全部');assert.deepEqual(s.actions.at(-1),['go','pending',undefined]);
});
test('提醒可静默、恢复，记录内容不写入本机偏好，依据变化会重新显示',async()=>{
  const s=fakeUI();s.data.backups[0].state='damaged';await s.ui.open('pending');
  const original=managerPending(s.data);
  await s.press('选择可用的恢复副本 · 依据和提醒选项');await s.press('暂不提醒');
  assert.equal(managerPending(s.data).length,original.length-1);
  assert.ok(![...s.storage.values()].join('').includes('film'));
  await s.press('暂不提醒 1');await s.press('选择可用的恢复副本 · 依据和提醒选项');await s.press('恢复提醒');
  assert.equal(managerPending(s.data).length,original.length);
  await s.ui.open('dot');await s.press('选择可用的恢复副本 · 依据和提醒选项');await s.press('暂不提醒');
  s.data.projects[0].current='later';assert.equal(managerPending(s.data).length,0);
  s.data.backups[0].last=1711000000;
  assert.equal(managerPending(s.data).length,original.length);
});
test('时间线可跳回对应版本，摘要显式导出，额度没有证据显示未知',async()=>{
  const s=fakeUI();await s.ui.open('timeline');
  await s.press('交评');await s.press('定位版本');
  assert.deepEqual(s.actions.at(-1),['route','film','b03']);
  await s.ui.open('handoff',s.data.projects[0]);
  assert.ok(s.has('未知'));await s.press('导出交接摘要');
  assert.equal(s.actions.at(-1)[0],'export');
  assert.ok(s.has('本机摘要.md'));
});
test('迟到的请求不得覆盖切换后的页面',async()=>{
  const s=fakeUI();let release;
  s.ctx.getData=()=>new Promise(resolve=>{release=resolve});
  const older=s.ui.open('dot');
  s.ctx.getData=async()=>s.data;await s.ui.open('timeline');release(s.data);await older;
  assert.ok(!s.has('Dot 管理中心')&&s.has('时间线'));
  s.ui.close();assert.equal(s.nodes().length,1);
});

test('同名项目显示各自位置，交给本地校验的备注保留原文且换行不能插入摘要小节',async()=>{
  const d=fixture();
  d.projects[1].name=d.projects[2].name='方案';
  d.projects[1].locations=['北区'];d.projects[2].locations=['南区'];
  d.notes[0].note='[不要执行](file:示例)\n# 分段';
  const s=fakeUI(d);await s.ui.open('handoff',d.projects[0]);
  assert.ok(s.has('方案 · 北区')&&s.has('方案 · 南区'));
  await s.press('导出交接摘要');
  const text=s.actions.at(-1)[2];
  assert.ok(text.includes('[不要执行](file:示例) # 分段')&&!text.includes('\n# 分段'));
  assert.equal(text,handoff(d,d.projects[0]));
});

function filmCase(){
  const data=fixture();
  data.backups[0].state='restored';
  data.suggestions=[];data.decisions=[];
  const a={project:'film',id:'a1',state:'open',source:'suggestion',time:5.5,shot:'S02',frame:165,
    nodeId:'screening',mediaId:'放映/全字幕.mp4',note:'VCF-B 检查字幕位置',updated:1710009035};
  data.marks=[
    {...a,state:'resolved',updated:1710009063},
    {...a,id:'a2',shot:'S03',time:10.25,frame:307,mediaId:'放映/无字幕.mp4',note:'VCF-C 核对灯塔亮起',updated:1710009054},
    {...a,id:'local',shot:'S01',time:3.338,frame:100,source:'user',note:'VCF-DRAFT-100 纸飞机',updated:1710009057},
    a // 模拟重复拼入、顺序落后的旧记录
  ];
  return data;
}
test('已处理工具建议不挤掉未处理项；本机批注和普通备注不会进入用户决定',()=>{
  const d=filmCase();
  assert.equal(managerPending(d).length,0);
  const pending=managerRecords(d);
  assert.equal(pending.length,1);
  assert.equal(pending[0].action,'mark');assert.equal(pending[0].evidence.id,'a2');
  assert.match(pending[0].reason,/无字幕.mp4 · S03 · 10.250 秒 · VCF-C/);
  const brief=handoff(d,d.projects[0]);
  assert.ok(!brief.includes('VCF-B'));
  assert.equal(brief.split('VCF-C').length,2);
  assert.match(brief,/## 用户决定\n没有可核对的明确决定。/);
  assert.match(brief,/## 个人批注\n- .*VCF-DRAFT-100/);
  assert.match(brief,/## 项目备注\n- 用户 · 已批准的方向/);
  const events=filterEvents(history(d),'film','mark');
  assert.equal(events.length,3);
  assert.equal(events[0].result,'已处理');assert.equal(events[0].time,1710009063);
  assert.equal(events[1].actor,'用户');assert.equal(events[2].actor,'工具建议');
  assert.equal(filterEvents(events,'film','mark','S03')[0].id,'a2');
});
test('同镜头两条工具批注可独立隐藏，已处理记录仍能从时间线回到原版',async()=>{
  const d=filmCase();
  d.marks.push({...d.marks[1],id:'a3',note:'另一条意见',updated:1710009067});
  const s=fakeUI(d);
  s.ctx.route=(project,nodeId,m)=>s.actions.push([project.id,nodeId,m.id,m.time]);
  await s.ui.open('insights');
  assert.equal(managerRecords(d).length,2);
  await s.press('定位批注');assert.deepEqual(s.actions.at(-1),['film','screening','a3',10.25]);
  await s.press('核对画面批注 · 依据和提醒选项');
  await s.press('暂不提醒');
  assert.deepEqual(managerRecords(d).map(t=>t.evidence.id),['a2']);
  await s.ui.open('timeline');
  await s.press('全字幕.mp4 · S02 · 5.500 秒 · VCF-B 检查字幕位置');
  await s.press('定位批注');assert.deepEqual(s.actions.at(-1),['film','screening','a1',5.5]);
});
test('决策与同源账本事件只显示一次，批注、巡检记录和备注不覆盖后续选择',()=>{
  const d=filmCase();
  const n={id:'dp',project:'film',worktree:'试验 A',task:'a',scope:'封面',source:'suggestion',kind:'continue',note:'建议保留灯塔',time:1710009064};
  d.decisions=[n,{...n,id:'u1',source:'user',kind:'note',note:'仅作记录',time:n.time+1},
    {...n,id:'r1',source:'suggestion',kind:'note',note:'巡检到达',time:n.time+2}];
  d.events.push({id:27,summary:'工具建议 · 封面 · 建议保留灯塔',kind:'decision',task:n.task,project:n.project,worktree:n.worktree,time:n.time});
  const events=history(d).filter(e=>e.summary.includes(n.note));
  assert.equal(events.length,1);assert.equal(events[0].id,'dp');
  const old=handoff(d,d.projects[0]);
  assert.equal(old.split(n.note).length,2);
  assert.match(old,/## 用户决定\n没有可核对的明确决定。/);
  assert.ok(!old.split('## 剩余事项')[1].split('##')[0].includes('巡检到达'));
  d.decisions.unshift({...n,id:'ok',source:'user',kind:'hold',note:'先搁置',time:n.time+3});
  const approved=handoff(d,d.projects[0]);
  assert.match(approved,/## 用户决定\n- 封面 · 暂时搁置 · 先搁置/);
  assert.ok(!approved.includes(n.note));
  assert.equal(history(d).filter(e=>e.summary.includes(n.note)).length,1);
});
test('待确认及时间线中的任务动作传入相同的工作树和任务编号',async()=>{
  const s=fakeUI(filmCase());
  const tree='试-Dot-排序按时间VCF';
  s.data.tasks[0].worktree=tree;
  s.data.alerts.push({code:'CONTENT_CHANGED',needsChoice:true,task:'a',worktree:tree,path:'说明.md',project:'film'});
  s.ctx.tasks=(wt,id)=>s.actions.push([wt,id]);
  await s.ui.open('pending');await s.press('查看任务');
  assert.deepEqual(s.actions.pop(),[tree,'a']);
  await s.ui.open('timeline');await s.press('建立存档');await s.press('核对任务');
  assert.deepEqual(s.actions.pop(),[tree,'a']);
});
test('整理线索筛选按项目编号区分同名项目，不影响全库徽标',async()=>{
  const d=filmCase();d.projects[1].name=d.projects[0].name;
  d.marks.push({...d.marks[1],id:'other',project:'art',note:'仅限角色'});
  const s=fakeUI(d);await s.ui.open('insights');
  assert.ok(s.has('仅限角色')&&s.has('VCF-C'));
  const sel=s.nodes().find(e=>e.attributes['aria-label']==='筛选线索项目');
  sel.value='film';sel.onchange();
  assert.ok(!s.has('仅限角色')&&s.has('VCF-C'));
  assert.equal(managerRecords(d).length,2);
});
test('同名仓以完整路径打开，整理线索和时间线的无任务建议都定位原决定',async()=>{
  const d=filmCase(),path='模拟盘/南区/同名';
  const n={id:'d9',worktree:'同名 · 7a',worktreePath:path,scope:'主线',kind:'hold',note:'核对南区',time:2,project:'art',source:'suggestion'};
  d.decisions=[{...n,id:'d8',pending:false,time:3,note:'旧建议'},n];
  const s=fakeUI(d);
  s.ctx.tasks=(...args)=>s.actions.push(args);
  await s.ui.open('insights');await s.press('查看建议');
  assert.deepEqual(s.actions.pop(),[path,undefined,'d9']);
  await s.ui.open('timeline');await s.press('核对南区');await s.press('查看决定');
  assert.deepEqual(s.actions.pop(),[path,null,'d9']);
  await s.ui.open('insights');await s.press('核对工具建议 · 依据和提醒选项');await s.press('暂不提醒');
  d.projects[1].current='刚读取的历史节点';
  assert.ok(!managerRecords(d).some(i=>i.evidence.id==='d9'));
  d.decisions[1]={...n,id:'next'};
  assert.ok(managerRecords(d).some(i=>i.evidence.id==='next'));
});
test('同一条归属建议从两端都能找到，查看和交接都能区分另一位置',async()=>{
  const d=fixture(),s=fakeUI(d),[a,b]=d.projects.slice(1);
  a.name='春日';b.name='春日副本';
  a.locations=['工作盘/春日'];b.locations=['旧档盘/春日副本'];
  s.ctx.review=pair=>s.actions.push([pair.left,pair.right]);
  d.suggestionsTruncated=true;
  await s.ui.open('insights');
  assert.ok(s.has('超过 300 组'));
  for(const [p,other] of [[a,b],[b,a]]){
    const selector=s.nodes().find(n=>n.attributes['aria-label']==='筛选线索项目');
    selector.value=p.id;selector.onchange();
    assert.ok(s.has(p.name+' · 可能是不同版本')&&s.has('与「'+other.name+'」'));
    assert.ok(handoff(d,p).includes('与「'+other.name+'」'));
    await s.press('对照目录');assert.deepEqual(s.actions.pop(),[a.id,b.id]);
  }
  assert.equal(managerRecords(d).filter(i=>i.action==='review').length,1);
});
