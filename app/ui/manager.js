'use strict';
/* Dot 管理中心与时间线共享历史。只有当前事实产生提醒；历史操作不重放为通知。 */
const {createManager,managerPending}=(()=>{
  const at=v=>Number.isFinite(Number(v))&&Number(v)>0?Number(v):0;
  const rows=v=>Array.isArray(v)?v:[];
  const two=n=>String(n).padStart(2,'0');
  const unique=v=>[...new Set(v.filter(Boolean))];
  function day(s){
    const d=new Date(s*1000);
    return s&&Number.isFinite(d.valueOf())?[d.getFullYear(),two(d.getMonth()+1),two(d.getDate())].join('.'):'时间未记录';
  }
  function clock(s){
    const d=new Date(s*1000);
    return s&&Number.isFinite(d.valueOf())?two(d.getHours())+':'+two(d.getMinutes()):'—';
  }
  function when(s){
    return !s?'暂无记录':(day(s)===day(Date.now()/1000)?'今天':day(s))+' '+clock(s);
  }
  const names={start:'开始任务',finish:'任务状态',offline:'离线线索',decision:'决定',head:'工作树',file:'文件变化',blocked:'操作拦截',fork:'开支线',
    save:'正式存档',backup:'备份',verify:'校验',restore:'恢复',failure:'异常',mode:'管理设置',pause:'管理设置',note:'备注',mark:'项目批注',scan:'盘点',version:'成果',progress:'进度'};
  const choices={continue:'继续方向',alternative:'保留备选',hold:'暂时搁置',resume:'重启意向',note:'项目备注',accept:'验收通过',reject:'未通过'};
  function source(v){return ({user:'用户',suggestion:'工具建议',local:'本地画布',system:'本地画布',demo:'模拟记录',dot:'Dot'})[v]||v||'来源未标记'}
  function toProject(data,id){
    return typeof id==='object'&&id?id:rows(data.projects).find(p=>p.id===id);
  }
  function projectOptions(data){
    const projects=rows(data.projects).filter(p=>!p.ignored),count=new Map();
    for(const p of projects)count.set(p.name,(count.get(p.name)||0)+1);
    return projects.map(p=>[p.id,count.get(p.name)===1?p.name:p.name+' · '+(p.locations?.[0]||p.id)]);
  }
  const mutedKey='vc20.manager.snoozed';
  function readMuted(){
    try{return new Set(rows(JSON.parse(localStorage.getItem(mutedKey)||'[]')))}catch{return new Set()}
  }
  // 保存小型键，避免将路径、备注、任务标题或敏感提示原文抄到 Webview 存储。
  function hintKey(parts){
    let seed=21713,b=127;
    for(const ch of JSON.stringify(parts)){seed=(Math.imul(seed,31)+ch.codePointAt(0))|0;b=Math.imul(b^ch.codePointAt(0),16777619)}
    return (seed>>>0).toString(36)+'-'+(b>>>0).toString(36);
  }
  function currentNode(p){
    const nodes=rows(p?.versions);
    return nodes.find(v=>v.id===p.current)||null;
  }
  // 画面位置用 time，登记日期用 updated。一个项目同一镜头可有多条独立意见。
  function marksOf(data){
    const byId=new Map();
    for(const m of rows(data.marks)){
      const p=toProject(data,m.project);
      if(!m.id||!p||p.ignored||!m.note)continue;
      const id=p.id+'/'+m.id,prev=byId.get(id);
      if(!prev||at(m.updated)>at(prev.updated))byId.set(id,m);
    }
    return [...byId.values()].sort((a,b)=>at(b.updated)-at(a.updated));
  }
  function markText(m){
    const media=m.mediaId?.split(/[\\/]/).at(-1);
    const video=!!m.shot||m.frame!=null;
    return [media&&!media.startsWith('file-')&&!/^[a-f0-9]{40}$/i.test(media)?media:'',
      m.shot,video&&Number.isFinite(m.time)?m.time.toFixed(3)+' 秒':'',m.note].filter(Boolean).join(' · ');
  }
  const explicit=n=>Object.hasOwn(choices,n.kind)&&n.kind!=='note';
  const decisionScope=n=>JSON.stringify([n.worktree||n.worktreePath||'',n.scope||'']);
  const pairReason=(other,e)=>'与「'+other.name+'」'+(e.reason?' · '+e.reason:'可能有关联，请核对两处原件。');
  function forProject(data,items,id){
    if(!id)return items;
    const project=toProject(data,id);
    return items.flatMap(i=>{
      if(i.project?.id===id)return [i];
      if(i.action!=='review'||i.evidence.right!==id||!project)return [];
      return [{...i,project,reason:pairReason(i.project,i.evidence)}]
    })
  }
  function collect(data={}){
    const items=new Map();
    function add(key,project,title,reason,label,action,priority,evidence,decision=false){
      if(project?.ignored||items.has(key))return;
      items.set(key,{key,project,title,reason,label,action,priority,evidence,decision});
    }
    const backupById=new Map();
    for(const b of rows(data.backups))for(const id of [b.id,b.project])if(id&&!backupById.has(id))backupById.set(id,b);
    for(const p of rows(data.projects)){
      if(p.ignored)continue;
      const backup=backupById.get(p.id),state=backup?.state;
      if(p.missing)add('location/'+p.id,p,'项目位置暂不可用','先保留原记录。目录恢复后可重新检查。','查看位置','archive',1,p);
      if(state==='damaged'){
        add('risk/'+p.id,p,'选择可用的恢复副本','最近的副本未通过校验。请查看其他副本，再决定从哪一份恢复。','查看备份','protect',0,backup,true);
      }else if(p.hasMissingRefs||state==='partial'||backup?.issues>0){
        add('risk/'+p.id,p,'工程依赖记录',backup?.issues?('备份中有 '+backup.issues+' 项未完整保护。'):'发现缺件或未核实的引用，原有记录已保留。','查看清单','protect',1,backup||p);
      }else if(p.protectedText&&!['verified','restored','stored'].includes(state)&&/未完整|尚无完整|未备份|无独立|未做独立|未独立|需要备份|部分保护/.test(p.protectedText)){
        add('risk/'+p.id,p,'备份范围',p.protectedText,'查看清单','protect',2,p);
      }
    }
    // 只有阻塞中的请求、尚未存档却变动的完成稿及真实的等待答复才升为待确认。
    // 路径使用完整工作树名。同一任务内多份文件只对应一次选择，证据保留到详情。
    const scope=(e,id)=>JSON.stringify([e.project,e.worktreePath||e.worktree||'',id]);
    const unresolved=new Set(),groups=new Map();
    for(const e of [...rows(data.uncertain),...rows(data.alerts).filter(a=>a.code==='UNCERTAIN')]){
      const p=toProject(data,e.project);
      if(!p||p.ignored)continue;
      const files=unique([...rows(e.files),e.path]);
      const key='interrupted/'+scope(e,[e.requestId||'',e.task||'',e.action||'',files]);
      if(e.task)unresolved.add(scope(e,e.task));
      add(key,p,'核对中断的写入','上次操作是否完成还不明确，已暂停重试。请先查阅请求结果。','核对结果','tasks',0,{...e,files},true)
    }
    for(const t of [...rows(data.waiting),...rows(data.tasks)]){
      const p=toProject(data,t.project),key=scope(t,t.id);
      if(!t.id||t.state!=='ask'||!t.question?.trim()||!p||unresolved.has(key))continue;
      add('waiting/'+key,p,'任务正在等待答复',t.question,'查看任务','tasks',1,{...t,task:t.id},true)
    }
    for(const e of rows(data.alerts)){
      if(!['PARTIAL','CONTENT_CHANGED'].includes(e.code))continue;
      const p=toProject(data,e.project),id=scope(e,e.task||e.path);
      if(!p||p.ignored||unresolved.has(id))continue;
      const decision=e.needsChoice===true;
      const key='files/'+e.code+'/'+id+'/'+decision;
      if(!groups.has(key))groups.set(key,{p,e,decision,paths:new Set()});
      if(e.path)groups.get(key).paths.add(e.path)
    }
    for(const [key,{p,e,decision,paths}] of groups){
      const files=[...paths].sort(),changed=e.code==='CONTENT_CHANGED';
      const label=files.length>1?files[0]+' 等 '+files.length+' 份文件':files[0];
      const reason=decision?'完成稿尚未存档，内容又有变动。请对比后决定要存哪些修改。':e.reason;
      add(key,p,changed?(decision?'复核完成后的修改':'后续修改'):'未存余稿',[label,reason].filter(Boolean).join(' · '),'查看任务','tasks',decision?1:3,{...e,files},decision)
    }
    for(const e of rows(data.suggestions)){
      const left=toProject(data,e.left),right=toProject(data,e.right);
      if(!left||!right||left.ignored||right.ignored||left.id===right.id)continue;
      add('pair/'+[left.id,right.id].sort().join('/'),left,'可能是不同版本',pairReason(right,e),'对照目录','review',4,e);
    }
    for(const m of marksOf(data)){
      if(m.state!=='open'||m.source!=='suggestion')continue;
      const p=toProject(data,m.project);
      add('mark/'+p.id+'/'+m.id,p,'核对画面批注',markText(m),'定位批注','mark',3,m);
    }
    // 同一工作树及范围取最新明确选择。普通笔记不覆盖决策，也不触发验收。
    const discussed=new Set();
    for(const n of [...rows(data.decisions)].sort((a,b)=>at(b.time)-at(a.time))){
      const p=toProject(data,n.project),scope=[p?.id,decisionScope(n)].join('/');
      if(!p||discussed.has(scope)||n.kind==='note'||!n.note||n.pending===false)continue;
      discussed.add(scope);
      if(n.source!=='suggestion'||n.resolved)continue;
      add('advice/'+scope,p,'核对工具建议',[n.scope,n.note].filter(Boolean).join(' · '),n.task?'查看任务':'查看建议','tasks',4,n);
    }
    for(const n of rows(data.notes)){
      const p=toProject(data,n.project);
      if(!p||n.resolved||!n.note||n.source!=='suggestion')continue;
      const existing=items.get('risk/'+p.id);
      if(existing&&!existing.decision&&existing.priority>0&&!existing.evidence?.note&&/核对|复核|缺失|缺件|备份/.test(n.note)){
        existing.reason+=' '+n.note;existing.evidence=n;continue;
      }
      add('note/'+p.id+'/'+(n.id||n.note),p,'核对工具建议',n.note,'查看依据','archive',4,n);
    }
    const muted=readMuted();
    return [...items.values()].sort((a,b)=>a.priority-b.priority).map(item=>{
      item.token=hintKey([item.key,item.reason,item.evidence?.id,item.evidence?.requestId,item.evidence?.round,
        item.evidence?.files,item.evidence?.last,item.action==='mark'?item.evidence.updated:item.evidence?.worktreePath]);
      item.muted=muted.has(item.token);return item;
    });
  }
  function managerPending(data){return collect(data).filter(item=>item.decision&&!item.muted)}
  function managerRecords(data){return collect(data).filter(item=>!item.decision&&!item.muted)}
  function history(data={}){
    const all=[],seen=new Set(),tasks=new Map(rows(data.tasks).map(t=>[t.id,t])),observed=new Set();
    function put(v){
      const p=toProject(data,v.project);
      if(p?.ignored||!v.summary)return;
      const key=JSON.stringify([p?.id,v.time,v.kind,v.summary,v.id]);
      if(seen.has(key))return;
      seen.add(key);
      all.push({...v,project:p,time:at(v.time),name:p?.name||v.worktree||'项目库',actor:source(v.actor)});
    }
    for(const p of rows(data.projects)){
      for(const node of rows(p.versions)){
        const label=node.milestone?'里程碑':node.flag||'成果版本';
        put({project:p,id:node.id,time:node.time,actor:node.ai||'来源未标记',kind:'version',node,
          summary:node.title||node.label||node.version,result:label,files:rows(node.files),taskTitle:node.summary});
      }
    }
    // 账本同时保留结构化决策和通用事件。仅在找到对应记录时折叠事件。
    const logKey=(project,worktree,task,summary)=>JSON.stringify([toProject(data,project)?.id,worktree||'',task||'',summary]);
    const logKeys=new Set(rows(data.decisions).map(n=>logKey(n.project,n.worktree,n.task,
      [n.source==='user'?'用户记录':'工具建议',n.scope,n.note].join(' · '))));
    for(const e of rows(data.events)){
      if(['file','progress','baseline'].includes(e.kind))continue;
      const task=tasks.get(e.task);
      const project=e.project||task?.project,worktree=e.worktree||task?.worktree;
      if(e.kind==='decision'&&logKeys.has(logKey(project,worktree,e.task,e.summary)))continue;
      if(task)observed.add(task.id);
      const saved=e.kind==='save';
      put({...e,project,worktree,actor:e.source||e.ai||task?.ai||'local',taskTitle:task?.title,
        result:({blocked:'已拦截',save:'已存档',fork:'已开线',finish:'已记录'})[e.kind]||'已记录',
        files:e.files||(saved&&task?.saved)||task?.files,evidence:e,commit:e.commit||(saved&&task?.commit),base:task?.base});
    }
    for(const t of rows(data.tasks)){
      if(observed.has(t.id))continue;
      put({project:t.project,id:t.id,task:t.id,worktree:t.worktree,worktreePath:t.worktreePath,summary:t.title,kind:'finish',actor:t.ai,time:t.updated||t.created,
        base:t.base,commit:t.commit,files:t.saved||t.files,evidence:t,result:({done:'已完成',run:'进行中',stop:'已中断',error:'异常',ask:'等待继续'})[t.state]||'已记录'});
    }
    for(const n of rows(data.notes)){
      put({id:n.id,time:n.time,summary:n.note,project:n.project,kind:'note',evidence:n,actor:n.source,
        result:n.source==='suggestion'?'建议':'已记录'});
    }
    for(const n of rows(data.decisions)){
      put({id:n.id,time:n.time,summary:n.note,project:n.project,kind:explicit(n)?'decision':'note',evidence:n,actor:n.source,
        task:n.task,worktree:n.worktree,worktreePath:n.worktreePath,decisionId:n.id,result:n.source==='suggestion'?'建议':choices[n.kind]||'已记录',commit:n.revision});
    }
    for(const m of marksOf(data)){
      put({id:m.id,time:m.updated,summary:markText(m),project:m.project,kind:'mark',evidence:m,actor:m.source,
        files:[m.mediaId],result:m.state==='resolved'?'已处理':'待处理'});
    }
    for(const v of rows(data.log)){
      if(['file','progress','baseline'].includes(v.kind))continue;
      put({...v,evidence:v,actor:v.source||'local',kind:v.kind||'scan',result:v.result||'已记录'});
    }
    for(const entry of rows(data.backupHistory)){
      const base={project:entry.project,actor:'local',id:entry.id,evidence:entry};
      put({...base,time:entry.time,kind:'backup',summary:'保存 '+entry.count+' 个文件 · '+entry.id.slice(0,8),result:entry.issues?'部分保护':'已留副本'});
      if(entry.checked)put({...base,time:entry.checked,kind:'verify',summary:'副本校验 · '+entry.id.slice(0,8),result:entry.state==='damaged'?'异常':'已校验'});
    }
    for(const f of rows(data.failures)){
      put({time:f.time,summary:f.reason,project:f.project,actor:'local',kind:'failure',result:'异常',evidence:f});
    }
    return all.sort((a,b)=>b.time-a.time);
  }
  function filterEvents(events,project,kind,query=''){
    const q=query.trim().toLocaleLowerCase();
    return events.filter(e=>(!project||e.project?.id===project)&&(!kind||e.kind===kind)&&
      (!q||[e.name,e.summary,e.actor,e.taskTitle,e.commit,e.node?.version,e.node?.branch,e.node?.summary,e.code,e.worktree,...rows(e.files).map(f=>typeof f==='string'?f:f.path||f.name)]
        .some(s=>String(s||'').toLocaleLowerCase().includes(q))));
  }
  function unionSeconds(intervals){
    let n=0,last=0;
    for(const [start,end] of [...intervals].sort((a,b)=>a[0]-b[0])){
      if(!start||end<=start||end<=last)continue;
      n+=end-Math.max(start,last);last=end;
    }
    return n;
  }
  function stats(data,p){
    const tasks=rows(data.tasks).filter(t=>toProject(data,t.project)?.id===p.id);
    const nodes=rows(p.versions),toolTimes=new Map(),intervals=[],waiting=[];
    for(const task of tasks){
      const tool=task.ai||'未标记';
      if(!toolTimes.has(tool))toolTimes.set(tool,[]);
      // 一个轮次可以在完成后再更新存档或验收。仅用起止时刻明确的区间统计。
      for(const segment of rows(task.intervals)){
        const pair=[at(segment.start),at(segment.end)];
        if(pair[0]<=0||pair[1]<=pair[0])continue;
        if(segment.state==='ask')waiting.push(pair);
        if(segment.state==='run'){intervals.push(pair);toolTimes.get(tool).push(pair)}
      }
    }
    return {count:tasks.length,versions:nodes.length,days:unique([...nodes.map(v=>v.time),...tasks.map(t=>t.created)].filter(at).map(day)).length,
      tools:unique([...nodes.map(v=>v.ai),...toolTimes.keys()]),elapsed:intervals.length?unionSeconds(intervals):null,
      wait:waiting.length?unionSeconds(waiting):null,
      toolTimes:[...toolTimes].map(([name,list])=>[name,list.length?unionSeconds(list):null])};
  }
  function handoff(data,p){
    const current=currentNode(p);
    const belongs=n=>toProject(data,n.project)?.id===p.id&&n.note;
    const decisions=rows(data.decisions).filter(n=>belongs(n)&&n.source==='user'&&explicit(n))
      .sort((a,b)=>at(b.time)-at(a.time))
      .map(n=>[n.scope,choices[n.kind],n.note].filter(Boolean).join(' · '));
    const notes=[...rows(data.notes).filter(n=>n.source!=='suggestion'),...rows(data.decisions).filter(n=>n.kind==='note')]
      .filter(n=>belongs(n)&&!n.resolved).sort((a,b)=>at(b.time)-at(a.time))
      .map(n=>[source(n.source),n.scope,n.note].filter(Boolean).join(' · '));
    const personal=marksOf(data).filter(m=>belongs(m)&&m.source==='user'&&m.state==='open').map(markText);
    const backup=rows(data.backups).find(b=>b.id===p.id||b.project===p.id);
    const backlog=forProject(data,collect(data),p.id);
    const start=current?[current.version,current.title||current.label,current.branch].filter(Boolean).join(' · '):'当前采用版本未确认';
    const pending=backlog.filter(i=>i.decision).map(i=>i.title+' · '+i.reason);
    const lines=['# '+p.name+' · 交接摘要','','当前状态　'+(p.status||'未知'),'继续起点　'+start,
      '保护范围　'+(p.protectedText||'尚未核实'),...(current?.summary?[current.summary]:[]),
      ...(/暂停|搁置/.test(p.status||'')?['项目已暂停或搁置，恢复制作前需重新确认范围。']:[])];
    function section(title,items,empty){lines.push('','## '+title,...(items.length?items.map(i=>'- '+i):[empty]))}
    section('用户决定',unique(decisions),'没有可核对的明确决定。');
    section('剩余事项',pending,'暂无已登记的待办。');
    const records=backlog.filter(i=>!i.decision).map(i=>i.title+' · '+i.reason);
    if(records.length)section('整理线索',records);
    if(personal.length)section('个人批注',personal);
    if(notes.length)section('项目备注',unique(notes));
    section('关键入口',rows(p.locations),'尚未登记位置。');
    if(backup?.issues)lines.push('','备份尚有 '+backup.issues+' 项需复核。');
    return lines.map(line=>line.replace(/[\x00-\x1f\x7f\u202a-\u202e\u2066-\u2069]+/g,' ')).join('\n');
  }

  const paths={
    mark:'M5 4h14a2 2 0 0 1 2 2v9a2 2 0 0 1-2 2h-9l-6 4v-4a2 2 0 0 1-1-2V6a2 2 0 0 1 2-2ZM7 9h10M7 13h6',
    tick:'M5 3h14q2 0 2 2v14q0 2-2 2H5q-2 0-2-2V5q0-2 2-2ZM7 12l3 3 7-7',
    fork:'M7 8v8m0-2c0-4 10 0 10-6M10 5a3 3 0 1 1-6 0 3 3 0 1 1 6 0m10 0a3 3 0 1 1-6 0 3 3 0 1 1 6 0M10 19a3 3 0 1 1-6 0 3 3 0 1 1 6 0',
    shield:'M4 5l8-3 8 3v7c0 4-4 8-8 10-4-2-8-6-8-10ZM8 12l3 3 5-6',
    tag:'M3 11V4a1 1 0 0 1 1-1h7l10 10-8 8zM8 8h.1',
    next:'M9 5l7 7-7 7',close:'M5 5l14 14M19 5 5 19',
    settings:'M3 6h3m4 0h11M3 12h11m4 0h3M3 18h5m4 0h9M6 6a2 2 0 1 0 4 0 2 2 0 1 0-4 0m8 6a2 2 0 1 0 4 0 2 2 0 1 0-4 0m-6 6a2 2 0 1 0 4 0 2 2 0 1 0-4 0',
    scan:'M20 10a8 8 0 0 0-14-4L3 9m0-5v5h5M4 14a8 8 0 0 0 14 4l3-3m0 5v-5h-5',
    quiet:'M3 3l18 18M8 5a6 6 0 0 1 10 5q0 3 1 4m-13-6q0 7-3 9h13m-6 3a3 3 0 0 0 4 0',
    clock:'M3 12a9 9 0 1 0 18 0 9 9 0 1 0-18 0M12 6v6l4 2',
    warning:'M2 20 12 3l10 17ZM12 10v4m0 3h.01',search:'M3 10a7 7 0 1 0 14 0 7 7 0 0 0-14 0M15 15l6 6',
    file:'M5 2h9l5 5v15H5ZM14 2v6h5M8 13h8M8 17h6',
    book:'M3 5a12 12 0 0 1 9 0 12 12 0 0 1 9 0v15a12 12 0 0 0-9 0 12 12 0 0 0-9 0ZM12 5v15',
    back:'M20 12H4m6-7-7 7 7 7',arrow:'M7 17 17 7M7 7h10v10',dots:'M4 12h.1m7.9 0h.1m7.9 0h.1'
  };
  function elem(parent,tag,cls,txt){
    const el=document.createElement(tag);if(cls)el.className=cls;
    if(txt!=null)el.textContent=String(txt);parent.append(el);return el;
  }
  const box=(p,c)=>elem(p,'div',c);
  const word=(p,v,c='')=>elem(p,'span',c,v);
  function icon(p,name){
    const ns='http://www.w3.org/2000/svg',g=document.createElementNS(ns,'svg'),path=document.createElementNS(ns,'path');
    g.setAttribute('class','mg-icon');g.setAttribute('aria-hidden','true');g.setAttribute('viewBox','0 0 24 24');
    path.setAttribute('d',paths[name]||paths.file);g.append(path);p.append(g);
  }
  function button(p,label,fn,ico='',cls=''){
    const b=elem(p,'button','mg-btn '+cls);b.type='button';
    if(ico)icon(b,ico);if(label)word(b,label);
    b.onclick=fn;return b;
  }
  function select(p,label,pairs,current,fn){
    const s=elem(p,'select','mg-select');s.setAttribute('aria-label',label);
    for(const [id,title] of pairs)elem(s,'option','',title).value=id;
    s.value=current;
    s.onchange=()=>fn(s.value);return s;
  }
  function message(p,text){return elem(p,'p','mg-muted',text)}
  function info(p,label,value){
    if(!value)return;
    const line=box(p,'mg-info');word(line,label);word(line,value);
  }
  function section(p,title){
    const head=box(p,'mg-section');elem(head,'h3','',title);return head;
  }
  function empty(p,text){
    const row=box(p,'mg-empty');icon(row,'tick');word(row,text);return row;
  }
  function elapsed(value){
    if(value==null)return '未记录';
    const h=Math.floor(value/3600),m=Math.floor(value/60)%60;
    return h?h+' 小时 '+m+' 分':m?m+' 分钟':value+' 秒';
  }
  function bytes(n){
    if(!Number.isFinite(n))return '未知';
    let size=n,i=0;while(size>=1024&&i<4){size/=1024;i++}
    return Number(size.toFixed(i?2:0))+' '+['B','KiB','MiB','GiB','TiB'][i];
  }
  function createManager(ctx){
    const {host}=ctx;
    let tab,project,items,historyRows,data,root,token=0,max=30,kind='',filter='',query='',muted=false,dlg,checking=false;
    function close(){
      token++;closePopup();root?.remove();root=null;
    }
    function closePopup(){
      if(!dlg)return;
      if(dlg.open)dlg.close();
      dlg.remove();dlg=null;
    }
    function popup(title){
      closePopup();dlg=elem(root,'dialog','mg-dialog');
      const header=box(dlg,'mg-dhead');elem(header,'h3','',title);
      const x=button(header,null,closePopup,'close','mg-quiet');x.setAttribute('aria-label','关闭');
      const scroll=box(dlg,'mg-dbody'),actions=box(dlg,'mg-dfoot');
      dlg.setAttribute('aria-label',title);
      dlg.showModal();return {scroll,actions};
    }
    async function run(fn){
      closePopup();
      try{return await fn()}catch(e){ctx.notify(String(e))}
    }
    function act(item){
      return run(()=>{
        if(item.action==='mark')return ctx.route(item.project,item.evidence.nodeId,item.evidence);
        if(item.action==='tasks'){
          const e=item.evidence;
          if(item.key.startsWith('interrupted/'))return ctx.tasks(e.worktreePath||e.worktree,null,null,'events');
          return ctx.tasks(e.worktreePath||e.worktree,e.task,!e.task&&item.key.startsWith('advice/')?e.id:null)
        }
        if(item.action==='review')return ctx.review(item.evidence);
        if(item.action==='protect')return ctx.protect(item.project);
        if(item.action==='route')return ctx.route(item.project,item.project?.current);
        return ctx.archive(item.project);
      });
    }
    function update(){
      items=collect(data).filter(i=>tab==='insights'?!i.decision:i.decision);
      historyRows=tab==='timeline'||tab==='dot'?history(data):[];
      ctx.onData?.(data);
    }
    function defer(item){
      const keys=readMuted();
      if(item.muted)keys.delete(item.token);else keys.add(item.token);
      try{localStorage.setItem(mutedKey,JSON.stringify([...keys].slice(-1000)))}
      catch{ctx.notify('未能保存本机提醒偏好，原记录不变。');return}
      closePopup();update();paint();
    }
    function inspectItem(item){
      const {scroll,actions}=popup(item.title);
      elem(scroll,'h4','',item.project?.name||'项目库');
      message(scroll,item.reason);
      const src=item.evidence||{};
      info(scroll,'依据',src.note?source(src.source):src.code?'当前保护提醒':src.left?'目录归属线索':'本机项目记录');
      info(scroll,'提示码',src.code);info(scroll,'工作树',src.worktree);info(scroll,'任务编号',src.task);
      if(item.action==='mark')markInfo(scroll,src);
      info(scroll,'所在工作树',src.worktreePath);
      if(src.files?.length)info(scroll,'涉及文件',src.files.join('、'));
      info(scroll,'相关位置',item.project?.locations?.join('、'));
      info(scroll,'另一位置',toProject(data,src.right===item.project?.id?src.left:src.right)?.locations?.join('、'));
      const stamp=item.action==='mark'?src.updated:src.time;
      info(scroll,'记录时间',stamp?when(stamp):'');
      message(scroll,'只隐藏本机的这一项，不改变版本、决定和保护状态。可在本页的「暂不提醒」中恢复。');
      button(actions,item.muted?'恢复提醒':'暂不提醒',()=>defer(item));
      button(actions,item.label,()=>act(item),'arrow','mg-primary');
    }
    function todoRow(p,item,first){
      const row=box(p,'mg-item');
      const img=box(row,'mg-cover');
      const cover=item.project?.cover;
      if(cover){
        const preview=elem(img,'img');preview.alt='';preview.loading='lazy';preview.src=cover;
        preview.onerror=()=>{preview.remove();icon(img,'file')};
      }else icon(img,item.action==='protect'?'shield':item.action==='review'?'fork':item.decision?'warning':'file');
      const copy=box(row,'mg-copy');
      elem(copy,'strong','',[item.project?.name||'项目库',item.title].join(' · '));
      const e=item.evidence;
      const full=e.worktreePath||e.worktree||item.project?.subtitle||item.project?.locations?.[0];
      const where=e.worktreePath?e.worktreePath.split(/[\\/]/).slice(-3).join(' / '):item.project?.locations?.[0]||full;
      const place=[where,e.taskTitle||e.title].filter(Boolean).join('  ·  ');
      if(place){const sub=word(copy,place,'mg-place');sub.title=full||place}
      const line=message(copy,item.reason);line.title=item.reason;
      const btn=button(row,item.label,()=>act(item),'',first?'mg-accent':'');icon(btn,'next');
      const extra=button(row,null,()=>inspectItem(item),'dots','mg-more mg-quiet');
      extra.setAttribute('aria-label',item.title+' · 依据和提醒选项');extra.title='查看依据或调整提醒';
    }
    function todo(p,full=false){
      const records=tab==='insights';
      const selection=full?forProject(data,items,filter):items;
      const current=selection.filter(i=>!i.muted),hidden=selection.filter(i=>i.muted);
      const title=section(p,records?'整理线索':full?'待确认':'待你确认');
      if(!full&&current.length)word(title,current.length,'mg-count');
      if(!full&&(current.length||hidden.length)){
        const all=button(title,'查看全部',()=>ctx.go?ctx.go('pending'):open('pending'),'','mg-quiet');icon(all,'next')
      }
      if(full&&items.length){
        const tools=box(title,'mg-tools');
        const ids=new Set(items.flatMap(i=>[i.project?.id,i.action==='review'?i.evidence.right:null]));
        const opts=projectOptions({projects:rows(data.projects).filter(v=>ids.has(v.id))});
        if(opts.length>1)select(tools,records?'筛选线索项目':'筛选待确认项目',[['','全部项目'],...opts],filter,id=>{filter=id;muted=false;paint()});
        if(hidden.length||muted){
          const tabs=box(tools,'mg-tabs');
          for(const [label,hiddenTab] of [[(records?'全部线索 ':'待处理 ')+current.length,false],['暂不提醒 '+hidden.length,true]]){
            const b=button(tabs,label,()=>{muted=hiddenTab;paint()},'','mg-tab');
            b.setAttribute('aria-pressed',String(muted===hiddenTab))
          }
        }
      }
      const show=full?(muted?hidden:current):current.slice(0,2);
      if(records){
        message(p,'这里保留工具建议和可选的整理记录。无需逐条确认，未操作的目录保持独立。');
        if(data.suggestionsTruncated)message(p,'版本线索超过 300 组，此处显示其中 300 组。')
      }
      if(!show.length){
        if(muted)return empty(p,'没有暂时隐藏的记录。');
        if(records)return empty(p,'暂无其他整理线索。');
        if(!full||filter||hidden.length)return empty(p,hidden.length?'其余事项已暂不提醒。':data.unavailable?'已检查的项目中没有待确认事项。':'暂无需要你处理的事项。');
        const clear=box(p,'mg-clear'),art=box(clear,'mg-done');
        art.setAttribute('aria-hidden','true');
        const line=box(art,'mg-track');elem(line,'i');elem(line,'i');elem(line,'i');icon(art,'tick');
        elem(clear,'h3','',data.unavailable?'已检查的项目暂无待确认事项':'没有需要你决定的事');
        const org=data.organization;
        message(clear,org?.folders?'已自动收起 '+org.repositories+' 个项目下的 '+org.folders+' 个子目录，文件位置不变。':'同名目录会分开保留，普通建议已归入整理线索。');
        const links=box(clear,'mg-clear-actions');
        if(ctx.library)button(links,'查看项目库',()=>ctx.library(),'','mg-primary');
        button(links,'整理线索',()=>ctx.go?ctx.go('insights'):open('insights'));
        return
      }
      const panel=box(p,'mg-pending');
      let shown=0;
      function more(){
        const end=Math.min(shown+30,show.length);
        for(;shown<end;shown++)todoRow(panel,show[shown],shown===0&&!records);
        if(shown<show.length){
          const next=button(p,'显示更多',()=>{next.remove();more()},'','mg-quiet mg-earlier')
        }
      }
      more()
    }
    function markInfo(scroll,mark){
      info(scroll,'版本节点',mark.nodeId);
      if(mark.frame!=null)info(scroll,'定位帧','第 '+mark.frame+' 帧');
      info(scroll,'批注编号',mark.id);
    }
    function inspect(e){
      const {scroll,actions}=popup('记录详情');
      elem(scroll,'h4','',e.summary);
      info(scroll,'发生时间',when(e.time));info(scroll,'项目',e.name);
      info(scroll,'操作',names[e.kind]||'项目记录');info(scroll,'执行来源',e.actor);info(scroll,'结果',e.result);
      info(scroll,'工作位置',e.worktree);info(scroll,'所属支线',e.node?.branch);
      info(scroll,'上一步',e.base||e.node?.parent||e.before);
      info(scroll,'成果版本',e.commit||e.node?.version||e.after);
      info(scroll,'任务编号',e.task);info(scroll,'请求编号',e.requestId);
      info(scroll,'错误代码',e.code);info(scroll,'依据',e.reason||e.node?.summary||e.evidence?.scope||e.taskTitle);
      info(scroll,'关联文件',rows(e.files).map(f=>typeof f==='string'?f:f.path||f.name).filter(Boolean).join('\n'));
      if(e.kind==='mark')markInfo(scroll,e.evidence);
      if(e.evidence?.source==='suggestion')message(scroll,'这是工具建议，需参考用户最终决定。');
      if(e.kind==='blocked'||e.kind==='failure')message(scroll,'这是历史异常。当前状态请查看保护提醒和最近一次成功核对。');
      if(e.project){
        button(actions,'交接与统计',()=>run(()=>ctx.go?ctx.go('handoff',e.project):open('handoff',e.project)),'book');
        if(e.kind==='mark')button(actions,'定位批注',()=>run(()=>ctx.route(e.project,e.evidence.nodeId,e.evidence)),'arrow','mg-primary');
        else if(['backup','verify','restore','failure'].includes(e.kind))button(actions,'查看备份',()=>run(()=>ctx.protect(e.project)),'shield','mg-primary');
        else if(e.node)button(actions,'定位版本',()=>run(()=>ctx.route(e.project,e.node.id)),'arrow','mg-primary');
        else button(actions,'查看项目档案',()=>run(()=>ctx.archive(e.project)),'file','mg-primary');
      }
      if(e.decisionId)button(actions,'查看决定',()=>run(()=>ctx.tasks(e.worktreePath||e.worktree,null,e.decisionId)),'tag');
      if(e.task||e.code)button(actions,'核对任务',()=>run(()=>ctx.tasks(e.worktreePath||e.evidence?.worktreePath||e.worktree,e.task)),'tick');
      if(!actions.childNodes.length)button(actions,'知道了',closePopup);
    }
    function entry(p,e){
      const b=elem(p,'button','mg-row');b.type='button';
      word(b,clock(e.time),'mg-hour').title=when(e.time);
      const glyph=({blocked:'warning',failure:'warning',save:'fork',fork:'fork',finish:'tick',version:'tick',
        mark:'mark',note:'file',backup:'shield',verify:'shield',restore:'shield'})[e.kind]||'tag';
      const ic=word(b,null,'mg-event mg-glyph-'+glyph);icon(ic,glyph);
      elem(b,'strong','',e.name);word(b,e.summary,'mg-summary');
      word(b,e.result,'mg-result'+(['已拦截','异常','部分保护','建议','待确认','待处理'].includes(e.result)?' mg-attention':''));
      icon(b,'next');b.onclick=()=>inspect(e);b.title=when(e.time)+' · '+e.name+' · '+e.actor+' · '+e.summary;
    }
    function timeline(p,full){
      const header=section(p,full?'时间线':'管家记录');
      const selectors=box(header,'mg-tools');
      if(full){
        const search=elem(selectors,'label','mg-search');icon(search,'search');
        const input=elem(search,'input');input.type='search';input.value=query;
        input.placeholder='搜索文件、批注或 AI';input.setAttribute('aria-label','搜索项目、文件、决定、批注或 AI');
        input.oninput=()=>{query=input.value;max=30;draw()};
      }
      const options=projectOptions(data);
      select(selectors,'筛选项目',[['','全部项目'],...options],filter,id=>{filter=id;max=30;draw()});
      select(selectors,'筛选操作',[['','全部操作'],...unique(historyRows.map(e=>e.kind)).map(k=>[k,names[k]||k])],kind,k=>{kind=k;max=30;draw()});
      const out=box(p,'mg-events');
      function draw(){
        out.replaceChildren();
        const events=filterEvents(historyRows,filter,kind,query);
        if(!events.length)return empty(out,'没有匹配的记录。');
        let previous='';
        for(const e of events.slice(0,max)){
          const date=day(e.time);
          if(full&&date!==previous){
            const line=box(out,'mg-day');
            word(line,date===day(Date.now()/1000)?'今天 · '+date:date);
            previous=date;
          }
          entry(out,e);
        }
        if(events.length>max){
          const more=button(out,'查看更早记录',()=>{max+=full?30:12;draw()},'','mg-quiet mg-earlier');icon(more,'next');
        }
      }
      draw()
    }

    function preferences(){
      const {scroll,actions}=popup('巡检设置');
      const tip=box(scroll,'mg-explain');
      elem(tip,'strong','','仅保存在本机');
      message(tip,'这些是接入偏好。保存不会建立定时任务，不会唤醒云端 Dot 或发送消息。');
      const timeLabel=elem(scroll,'label','mg-pref');word(timeLabel,'每日巡检期望时间');
      const time=elem(timeLabel,'input','mg-select');time.type='time';time.required=true;
      time.value=data.settings?.time||'21:00';
      const zone=Intl.DateTimeFormat().resolvedOptions().timeZone;
      message(scroll,'时间按本机时区 '+zone+' 展示。正式启用前需另行核对调度来源和时区。');
      const opt=elem(scroll,'label','mg-pref');
      word(opt,'仅重要事项提醒');const quiet=elem(opt,'input');quiet.type='checkbox';quiet.checked=data.settings?.quiet!==false;
      message(scroll,'待确认只显示需要你决定的事。目录关联、一般提醒和工具建议可在「整理线索」查看。');
      const error=message(scroll,'');error.setAttribute('role','status');
      button(actions,'取消',closePopup);
      const save=button(actions,'保存本机偏好',async()=>{
        if(!time.value||!time.checkValidity()){time.reportValidity();return}
        const ticket=token,old=dlg;save.disabled=true;
        try{
          const value=await ctx.saveSettings({time:time.value,quiet:quiet.checked});
          if(ticket!==token||dlg!==old)return;
          data.settings=value;closePopup();ctx.onData?.(data);paint();ctx.notify('本机偏好已保存。云端计划未变更。');
        }catch(e){error.textContent=String(e)}
        finally{save.disabled=false}
      },'','mg-primary');
    }
    async function check(){
      if(checking)return;
      const ticket=token;
      checking=true;paint();
      try{
        const next=await ctx.check();
        if(ticket!==token)return;
        data=next;update();
        if(data.unavailable){ctx.notify('部分工作树未能核对，保留上次完整检查时间。');return}
        if(!data.checked){ctx.notify('没有完整的本机检查结果，请核实连接状态。');return}
        const remaining=items.filter(i=>!i.muted).length;
        ctx.notify('已核对本机项目。'+(remaining?'有 '+remaining+' 项待确认。':'暂无待确认事项。'));
      }catch(e){if(ticket===token)ctx.notify('本地检查未完成，保留上次结果。'+String(e))}
      finally{if(ticket===token){checking=false;paint()}}
    }
    function dot(p){
      const top=box(p,'mg-top');
      const face=box(top,'mg-avatar');face.setAttribute('aria-hidden','true');elem(face,'i');
      const copy=box(top,'mg-head');
      elem(copy,'h2','','Dot 管理中心');
      const line=box(copy,'mg-system');
      const checked=word(line,null,'mg-last');elem(checked,'i',data.checked?'mg-active':'mg-unknown');
      word(checked,data.checked?'本机检查 '+when(data.checked):'本机尚未巡检');
      const cloud=word(line,null,'mg-plan');icon(cloud,'clock');word(cloud,'云端计划未核实');
      cloud.title='本机期望时间 '+(data.settings?.time||'21:00')+'，未连接云端调度器。';
      const quiet=word(line,null,'mg-policy');icon(quiet,data.settings?.quiet===false?'tick':'quiet');word(quiet,data.settings?.quiet===false?'全部动态提醒':'仅重要事项提醒');
      const controls=box(top,'mg-tools');
      button(controls,'巡检设置',preferences,'settings').disabled=checking;
      const start=button(controls,checking?'本地检查中':'立即巡检',check,'scan','mg-primary');
      start.disabled=checking;
      start.title='只在本机检查已登记项目，不唤醒云端 Dot。';
      todo(p,false);timeline(p,false);
    }
    function summary(p){
      const projects=rows(data.projects).filter(v=>!v.ignored);
      const top=section(p,'交接与统计'),tools=box(top,'mg-tools');
      button(tools,'返回',()=>ctx.back(),'back');
      if(!projects.length)return empty(p,'还没有可用项目。');
      const current=toProject(data,project?.id||project)||projects[0];
      project=current;
      select(tools,'交接项目',projectOptions(data),current.id,id=>{project=id;paint()});
      const text=handoff(data,current),stat=stats(data,current);
      const archive=rows(data.backups).find(b=>b.project===current.id||b.id===current.id);
      const layout=box(p,'mg-handoff'),left=box(layout,'mg-block');
      const heading=box(left,'mg-htitle');elem(heading,'h3','',current.name);
      if(current.demo)word(heading,'模拟项目','mg-marker');
      const doc=box(left,'mg-brief');
      for(const line of text.split('\n').slice(2)){
        if(line.startsWith('## '))elem(doc,'h4','',line.slice(3));
        else if(line.startsWith('- '))elem(doc,'p','mg-bullet',line.slice(2));
        else if(/^(当前状态|继续起点|保护范围)　/.test(line))info(doc,line.slice(0,4),line.slice(5));
        else if(line)elem(doc,'p','',line);
      }
      const ops=box(left,'mg-tools');
      button(ops,'回到画布',()=>ctx.route(current,current.current),'arrow');
      const output=elem(left,'p','mg-muted');output.setAttribute('role','status');
      const exportBtn=button(ops,'导出交接摘要',async()=>{
        exportBtn.disabled=true;output.textContent='正在生成本地摘要…';
        try{
          // 交给本机导出端先检查原文，再与返修清单共用 Markdown 转义。
          const file=await ctx.exportHandoff(current.id,text);
          output.textContent='已新建本地文件 '+(file?.path||file)+'。没有对外发送。';
        }catch(e){output.textContent='未完成导出。'+String(e)}
        finally{exportBtn.disabled=false}
      },'book','mg-primary');
      const right=box(layout,'mg-block');
      elem(right,'h3','','项目统计');
      info(right,'活动天数',stat.days?stat.days+' 天':'未记录');
      info(right,'已登记任务',stat.count+' 项');
      info(right,'版本节点',stat.versions+' 个');
      info(right,'本地备份用量',bytes(archive?.used));
      info(right,'参与工具',stat.tools.join('、')||'未知');
      info(right,'AI 活跃时长',elapsed(stat.elapsed));
      for(const [name,sec] of stat.toolTimes)info(right,name,elapsed(sec));
      info(right,'等待确认',elapsed(stat.wait));
      info(right,'可核实用量','未知');
      message(right,'活跃时长只采用有明确起止的工作区间，并行时段合并计算。等待时间单独列出。没有用量证据时，不从任务数推算额度和人工工时。');
      const shortcuts=box(right,'mg-tools');
      button(shortcuts,'查看档案',()=>ctx.archive(current),'file');
      button(shortcuts,'备份与恢复',()=>ctx.protect(current),'shield');
    }
    function paint(){
      if(!root)return;
      closePopup();root.replaceChildren();
      if(data.unavailable)message(root,'有 '+data.unavailable+' 个工作树暂时无法核对。以下只列出可读取的记录，请检查目录和连接。');
      if(tab==='dot')dot(root);
      else if(tab==='timeline')timeline(root,true);
      else if(tab==='pending'||tab==='insights')todo(root,true);
      else summary(root);
    }
    async function open(which='dot',p){
      close();data=null;items=[];tab=which;project=p;filter=tab==='timeline'?(p?.id||p||''):'';kind=query='';max=tab==='dot'?5:30;muted=checking=false;
      const current=token;
      root=elem(host,'section','mg-page mg-page-'+which);
      root.setAttribute('aria-label',({dot:'Dot 管理中心',timeline:'时间线',pending:'待确认',insights:'整理线索',handoff:'交接与统计'})[which]||'项目管理');
      const progress=message(root,'正在读取本机记录…');
      try{
        const result=await ctx.getData(which);
        if(token!==current)return;
        data=result;update();paint();
      }catch(e){
        if(current!==token)return;
        progress.textContent='本地记录未能读取。'+String(e);
        button(root,'重试',()=>open(which,p),'scan');
      }
    }
    // 任务继续后原地撤下问题。保留筛选和滚动位置，列表未变时不重建控件。
    function syncPending(next){
      if(tab!=='pending'||!root||!data||dlg?.open)return;
      const newer=collect(next).filter(i=>i.decision);
      const stamp=list=>JSON.stringify(list.map(i=>[i.token,i.muted]));
      if(stamp(items)===stamp(newer)&&data.unavailable===next.unavailable)return;
      const y=root.scrollTop;
      items=newer;data=next;
      if(filter&&!items.some(i=>i.project?.id===filter))filter='';
      if(muted&&!items.some(i=>i.muted))muted=false;
      paint();root.scrollTop=y
    }
    return {open,close,syncPending};
  }
  if(typeof module!=='undefined'&&module.exports)module.exports={collect,history,filterEvents,unionSeconds,stats,handoff,managerPending,managerRecords,createManager};
  return {createManager,managerPending};
})();
