'use strict';
// 发展路线是 Git 父关系的有界投影。显示当前工作树及最近有独立提交的支线，完整图在 Git 历史。
function projectCommits(graph){
  const entries=graph.commits||[];
  const commits=new Map(entries.map(c=>[c.h,c]));
  const labels=new Map(),flags=new Map(),tasks=new Map();
  for(const [name,hash] of Object.entries(graph.branches||{})){
    const list=labels.get(hash)||[];
    list.push(name);labels.set(hash,list)
  }
  for(const [name,hash] of graph.flags||[])if(!flags.has(hash))flags.set(hash,name);
  for(const task of graph.tasks||[]){
    const hash=task.commit||task.base;
    if(!hash)continue;
    const list=tasks.get(hash)||[];list.push(task);tasks.set(hash,list)
  }
  let partial=!!graph.partial;
  const chosen=new Map(),ordered=[];
  function trace(head,lane,limit){
    const path=[],seen=new Set();
    let hash=head;
    while(hash&&!chosen.has(hash)){
      const item=commits.get(hash);
      if(!item||seen.has(hash)||path.length>=limit){partial=true;break}
      seen.add(hash);path.push(item);hash=item.p?.[0]
    }
    let parent=chosen.has(hash)?hash:'';
    for(const item of path.reverse()){
      const tip=labels.get(item.h)||[];
      const live=graph.head_sha===item.h;
      const refs=tip.filter(v=>v!==graph.head);
      const flag=flags.get(item.h)||'';
      const n={id:item.h,version:item.h,parent,lane,parents:item.p||[],commit:true,gitPath:graph.path,
        title:item.s||'未填写说明',label:item.s||item.h.slice(0,8),branch:live?graph.head||'游离版本':tip[0]||'',
        flag:live?'当前版本':flag,milestone:!!flag&&!live,time:Math.floor(Date.parse(item.d)/1000)||0,
        ai:({codex:'Codex',claude:'Claude Code',dot:'Dot'})[item.ai?.[0]]||item.ai?.[0]||'未署名',
        changes:item.n||0,files:(item.f||[]).map(([change,path])=>({change,path,name:path})),
        media:[],tasks:tasks.get(item.h)||[],refs:tip,
        summary:[flag&&live?'标签 · '+flag:'',refs.length>1?'另有 '+(refs.length-1)+' 条分支指向这里':'',
          item.p?.length>1?'合并自 '+item.p.slice(1,4).map(h=>h.slice(0,8)).join('、'):'',
          item.p?.length&&!parent?'更早的提交可在 Git 历史里查看。':''].filter(Boolean).join('　')};
      chosen.set(n.id,n);ordered.push(n);parent=n.id
    }
  }
  if(graph.head_sha)trace(graph.head_sha,0,64);
  const branches=[...labels.keys()].filter(h=>!chosen.has(h)).sort((a,b)=>
    (Date.parse(commits.get(b)?.d)||0)-(Date.parse(commits.get(a)?.d)||0));
  let count=0;
  for(const head of branches){
    if(!commits.has(head)){partial=true;continue}
    if(chosen.has(head))continue;
    if(count>=4){partial=true;break}
    trace(head,[-1,1,-2,2][count++],8)
  }
  return {versions:ordered,current:chosen.has(graph.head_sha)?graph.head_sha:'',partial:partial||commits.size>chosen.size};
}
