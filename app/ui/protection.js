'use strict';

/* 保护中心从后端取清单。只接受项目或版本编号，没有手填源路径和覆盖操作。 */
const PC_MIB=1024**2;
function protectionSize(bytes){
  if(!Number.isFinite(bytes)||bytes<0)return '未知';
  const units=['B','KiB','MiB','GiB','TiB'];
  let i=0;while(bytes>=1024&&i<units.length-1){bytes/=1024;i++}
  return Number(bytes.toFixed(i===0?0:2))+' '+units[i];
}
function protectionTime(seconds){
  return Number.isFinite(seconds)&&seconds>0?
    new Date(seconds*1000).toLocaleString('zh-CN',{hour12:false}):'暂无记录';
}
function protectionPolicy(p){return p==='C'?'完整保护':p==='B'?'标准保护':'策略未知'}
function protectionStateLabel(s){
  return ({none:'尚未备份',stored:'已存入本机',partial:'仅部分文件',verified:'文件已校验',restored:'已导出至新目录',damaged:'校验异常'})[s]||'待核对';
}
function protectionBudget(total,limit,reserve){
  const valid=(s,min)=>/^\d+$/.test(s)&&Number(s)>=min&&Number(s)<=PC_MIB;
  if(!valid(total,1)||!valid(limit,1)||!valid(reserve,0))
    throw Error('请填写整数 MiB，范围 1 到 1,048,576，最低预留可填 0。');
  if(Number(limit)>Number(total))throw Error('项目上限不能超过总容量上限。');
  return {total:Number(total)*PC_MIB,limit:Number(limit)*PC_MIB,reserve:Number(reserve)*PC_MIB};
}
function createProtectionPanel(ctx){
  const {content,dialog,btn,ico,choice,badge,box,label,explanation,section,modal,bottom,notify,fail,
    active,locked,lock,scan,hasProjects}=ctx;
  let project='',generation=0,view,tab='sources';
  const request=(action,args={})=>call('protect',{request:{action,...args}});
  function button(parent,name,handler,icon,primary=false){
    return btn(parent,name,()=>{if(!locked())return handler()},icon,primary?'lc-primary':'');
  }
  const nameOf=id=>view.projects.find(p=>p.id===id)?.name||'历史项目';
  const identify=p=>view.projects.some(v=>v.id!==p.id&&v.name===p.name)?p.name+' · '+ctx.location(p.id):p.name;
  const archiveInfo='仅备份本包的项目库、任务账本，以及星屿便签 Git 中已存的分支、标签和备份点。未存草稿和真实项目不在范围内。';
  function banner(parent,msg,warn=true){
    const row=box(parent,'pc-message'+(warn?' pc-alert':''));
    ico(row,warn?'drive':'shield');
    h('span','',msg,row);
    return row;
  }
  function stamp(parent,s){
    const flagged=s.state==='damaged'||s.state==='partial'||s.issues>0;
    badge(parent,protectionStateLabel(s.state),flagged?'lc-warn':['verified','restored'].includes(s.state)?'lc-ok':'');
    if(s.issues>0)badge(parent,'需核对 '+s.issues+' 项','lc-warn');
  }
  function info(parent,name,value){
    const row=box(parent,'pc-pair');label(row,name);h('span','lc-path',value,row);return row;
  }
  function metrics(parent,pairs){
    const list=box(parent,'pc-metrics');
    for(const [k,v] of pairs){const c=box(list,'pc-metric');label(c,k);h('strong','',v,c)}
  }
  function quota(parent,title,used,cap){
    const row=box(parent,'pc-quota'),text=box(row,'pc-quota-text');
    label(text,title);h('strong','',protectionSize(used)+' / '+protectionSize(cap),text);
    const meter=h('progress','',null,row);meter.setAttribute('aria-label',title);
    if(cap>0&&Number.isFinite(used)){
      meter.max=cap;meter.value=Math.min(used,cap);
      if(used>=cap)row.classList.add('pc-quota-full');
    }
  }
  function access(){
    if(view.online!==true)return '备份库暂不可用。保留历史记录，暂停备份、校验和恢复。';
    return view.sameDisk===false?'本次只校验文件，不验证工程能否重开。':
      '若副本和原件位于同一块物理盘，整盘损坏会同时影响两份文件。请另留异盘副本。';
  }
  function isBusy(on){
    lock(on);dialog.inert=on;
    content.inert=on;
  }
  // 执行一次即作废当前确认框。结果未知时先检查历史，禁止直接重发。
  async function operate(description,operation,result){
    if(locked()||!active())return;
    const gen=++generation;
    isBusy(true);
    if(dialog.open)dialog.close();
    notify(description);
    let reply,error;
    try{reply=await operation()}catch(e){error=String(e)}
    finally{isBusy(false)}
    if(gen!==generation||!active())return;
    if(error){
      await open();
      if(active())notify(error+' 请核对历史版本和异常记录后再试。',true);
      return;
    }
    if(result)return result(reply);
    notify('');
  }
  async function open(){
    if(locked())return;
    const gen=++generation;
    content.replaceChildren();
    explanation(content,'正在核对本机备份库…');
    try{
      const v=await request('protection',project?{project}:{});
      if(gen!==generation||!active())return;
      if(!Array.isArray(v?.projects)||!Array.isArray(v?.history))throw Error('未取得有效的备份清单。');
      view=v;
      render();
    }catch(e){
      if(gen!==generation||!active())return;
      content.replaceChildren();
      banner(content,String(e));
      button(content,'重新读取备份中心',open,'refresh');
      if(project)button(content,'查看全部项目',()=>switchProject(''),'library');
    }
  }
  function select(id){project=id||'';tab=project?'history':'sources'}
  function switchProject(id){
    if(locked())return;
    if(dialog.open)dialog.close();
    select(id);notify('');content.scrollTop=0;return open();
  }
  function render(){
    content.replaceChildren();
    const root=box(content,'pc-root');
    const cur=view.projects.find(p=>p.id===project);
    const toolbar=box(root,'pc-toolbar');
    const pairs=[['','全部项目'],...view.projects.map(p=>[p.id,identify(p)])];
    if(project&&!cur)pairs.push([project,'历史项目']);
    if(cur)button(toolbar,'全部项目',()=>switchProject(''),'library');
    choice(toolbar,'选择备份项目',pairs,project,switchProject);
    if(cur&&cur.kind!=='历史项目'){
      button(toolbar,'保护设置',()=>settings(cur)).disabled=!view.online;
      const plan=button(toolbar,'预览备份',()=>preview(cur),'shield',true);
      plan.disabled=!view.online;
    }
    const hero=box(root,'pc-hero');
    const main=box(hero,'pc-header');
    const emblem=box(main,'pc-emblem');ico(emblem,'drive');
    const info=box(main,'pc-title');
    const title=cur?identify(cur):'本机备份库';
    h('h3','lc-titlecut',title,info).title=title;
    const desc=box(info,'pc-meta');
    if(cur){badge(desc,protectionPolicy(cur.policy));stamp(desc,cur)}
    else label(desc,view.projects.length+' 个项目 · '+view.history.length+' 份备份');
    badge(main,view.online?'备份库在线':'备份库离线',view.online?'lc-ok':'lc-warn');
    const stats=box(hero,'pc-space');
    if(view.online)quota(stats,'对象和残片已用',view.used,view.total);
    else label(stats,'备份库用量未知');
    if(cur)quota(stats,'本项目已用',cur.used,cur.limit);
    const free=box(stats,'pc-free');
    label(free,'磁盘可用 '+(view.online?protectionSize(view.free):'未知'));label(free,'最低预留 '+protectionSize(view.reserve));
    h('div','lc-path pc-location',view.root||'备份目录暂不可用',hero);
    banner(hero,access());
    if(cur?.id==='canvas')explanation(hero,archiveInfo);
    if(!hasProjects()&&!project){
      const intro=box(root,'pc-callout');
      explanation(intro,'还没有已登记的项目。先选择项目位置，再核对备份范围。');
      button(intro,'前往整理',scan,'scan');
    }
    const tabs=box(root,'pc-tabs');
    for(const [id,caption] of [...(project?[]:[['sources','项目保护']]),['history','历史版本'],['failures','异常记录']]){
      const b=btn(tabs,caption,()=>{tab=id;render()},null,'pc-tab');
      b.setAttribute('aria-pressed',String(tab===id));
    }
    const panel=box(root,'pc-panel');
    if(tab==='sources'&&!project)sources(panel);
    else if(tab==='failures')failures(panel);
    else history(panel,cur);
  }
  function sources(panel){
    if(!view.projects.length)explanation(panel,'没有可用项目。请先添加项目目录。');
    for(const p of view.projects){
      const b=btn(panel,null,()=>switchProject(p.id),null,'pc-project');
      b.title=identify(p);
      const emblem=box(b,'pc-emblem');ico(emblem,p.id==='canvas'?'library':libraryFileType(p.kind,false));
      const info=box(b,'pc-title');
      h('strong','lc-cut',identify(p),info);
      label(info,[p.kind,protectionPolicy(p.policy),p.count+' 份备份',p.last?protectionTime(p.last):''].filter(Boolean).join(' · '));
      const values=box(b,'pc-meta');stamp(values,p);
      ico(b,'arrow');
    }
  }
  function failures(panel){
    const errors=(view.failures||[]).filter(e=>!project||!e.project||e.project===project);
    if(!errors.length){explanation(panel,'暂无异常记录。');return}
    for(const e of errors){
      const row=box(panel,'pc-row');
      h('strong','',e.project?nameOf(e.project):'备份库',row);
      label(row,protectionTime(e.time));
      explanation(row,e.reason||'待核对');
    }
  }
  function history(panel,cur){
    if(!view.history.length){
      const empty=box(panel,'pc-empty');
      ico(empty,'clock');h('h3','','还没有备份记录',empty);
      explanation(empty,cur?'点“预览备份”核对文件和预算。确认后才会写入备份库。':'从项目保护中选择项目，核对清单后再备份。');
      return;
    }
    for(const s of [...view.history].sort((a,b)=>b.time-a.time)){
      const row=box(panel,'pc-row');
      const top=box(row,'pc-header'),info=box(top,'pc-title');
      h('strong','lc-titlecut',s.name||nameOf(s.project),info);
      label(info,protectionTime(s.time)+' · '+protectionPolicy(s.policy)+' · '+s.count+' 个文件 · '+s.id.slice(0,8));
      const statuses=box(top,'pc-meta');stamp(statuses,s);
      const facts=box(row,'pc-meta');
      label(facts,'文件合计 '+protectionSize(s.logical));label(facts,'新增占用 '+protectionSize(s.added));
      if(s.checked)label(facts,'曾校验 '+protectionTime(s.checked));
      const ops=box(row,'pc-actions');
      button(ops,'查看明细',()=>inspect(s),'list').disabled=!view.online;
      if(s.restored){
        const locate=button(ops,'查看恢复目录',()=>locateResult(s),'out');
        locate.disabled=!view.online;
      }
      const verify=button(ops,'校验副本',()=>verifyVersion(s),'shield');
      verify.disabled=!view.online;
      const restore=button(ops,'恢复到新目录',()=>restoreVersion(s),'folder');
      restore.disabled=!view.online||s.state==='damaged';
    }
  }
  function locateResult(s){
    return operate('正在打开恢复目录…',()=>request('showRecovery',{snapshot:s.id}));
  }
  function settings(p){
    const pane=modal('保护设置');
    const f=h('form','lc-form pc-form',null,pane);
    h('strong','lc-path',p.name,f);
    explanation(f,'设置仅影响当前程序目录。额度不足时停止写入，不会清理旧副本。');
    const policies=choice(f,'本项目保护策略',[['B','标准保护 · B'],['C','完整保护 · C']],p.policy,()=>{});
    explanation(f,'标准保护优先关键成果和必要依赖；完整保护扩大过程稿的范围。实际收录以预览清单为准。');
    const fields=[];
    for(const [name,amount] of [['备份库总上限',view.total],['本项目上限',p.limit],['磁盘最低预留',view.reserve]]){
      const row=h('label','pc-field',null,f);h('span','',name,row);
      const input=h('input','lc-field',null,row);input.value=String(amount/PC_MIB);input.type='number';input.required=true;
      input.step='1';input.min=fields.length===2?'0':'1';input.max=String(PC_MIB);
      fields.push(input);label(row,'MiB');
    }
    explanation(f,'总上限包括内容对象和传输残片。清单、数据库和恢复目录另占空间。最低预留对全部项目生效。');
    const ops=bottom();button(ops,'取消',()=>dialog.close());
    button(ops,'保存设置',()=>f.requestSubmit(),null,true);
    f.onsubmit=e=>{
      e.preventDefault();
      let args;
      try{args=protectionBudget(...fields.map(v=>v.value.trim()))}catch(e){fail(e);return}
      return operate('正在保存保护设置…',()=>request('configureBackup',{project:p.id,policy:policies.value,...args}),updated=>{
        view=updated;notify('保护设置已保存。');render();
      });
    };
  }
  function preview(p){
    return operate('正在核对源文件、依赖和可用空间…',()=>request('planBackup',{project:p.id,policy:p.policy}),plan=>{
      if(plan?.project!==p.id||plan.policy!==p.policy||!Array.isArray(plan.files))return notify('预览与所选项目或策略不符，请重新检查。',true);
      notify('');fileDrawer(plan,identify(p),true);
    });
  }
  function inspect(s){
    return operate('正在读取历史清单…',()=>request('backupDetail',{snapshot:s.id}),detail=>{
      if(detail?.id!==s.id||!Array.isArray(detail.files))return notify('未取得对应版本的文件清单。',true);
      notify('');fileDrawer(detail,s.name||nameOf(s.project),false);
    });
  }
  function fileDrawer(plan,title,isPreview){
    const pane=modal(isPreview?'备份预览':'备份明细',true);
    h('h3','lc-path',title,pane);
    if(plan.project==='canvas')explanation(pane,archiveInfo);
    else if(plan.files?.some(f=>f.included&&f.role==='Git 历史'))explanation(pane,'恢复时，「Git 仓库」保留本地分支、标签和备份引用。工作文件另存一份，不覆盖已提交版本。');
    const details=box(pane,'pc-meta');
    badge(details,protectionPolicy(plan.policy));
    if(isPreview)label(details,'确认后写入本机备份库');
    else{stamp(details,plan);label(details,protectionTime(plan.time))}
    metrics(pane,[['收录文件',plan.count+' 个'],['文件合计',protectionSize(plan.logical)],['新增占用',protectionSize(plan.added)]]);
    if(isPreview&&Number.isFinite(plan.projectAdded)){
      info(pane,'本项目新增用量',protectionSize(plan.projectAdded));
      if(plan.projectAdded!==plan.added)explanation(pane,'相同内容可复用已有副本，项目用量按本项目引用的文件另算。');
    }
    if(!isPreview){
      info(pane,'版本编号',plan.id);
      if(plan.restored)info(pane,'恢复目录',plan.restored);
    }
    if(plan.issues>0)banner(pane,plan.issues+' 项需核对。仅能保护清单内可用的文件。');
    if(isPreview&&plan.reason)banner(pane,plan.reason);
    if(isPreview){
      info(pane,'目标位置',view.root);
      if(plan.ticket)explanation(pane,'预览有效期约为 10 分钟。若源文件或预算改变，请重新核对。');
    }
    explanation(pane,access());
    const files=section(pane,'文件与依赖');
    const controls=box(files,'pc-filter');
    const filter=choice(controls,'文件状态',[['all','全部'],['risk','缺失或未核实'],['included','将收录或已收录'],['excluded','未收录']], 'all',()=>draw());
    const search=h('input','lc-field',null,controls);search.type='search';search.placeholder='搜索路径、角色或原因';search.setAttribute('aria-label',search.placeholder);
    const results=box(files,'pc-files');
    const risk=f=>f.status==='missing'||f.status==='unknown';
    const ordered=[...plan.files].sort((a,b)=>Number(risk(b))-Number(risk(a))||Number(b.required)-Number(a.required));
    function draw(){
      results.replaceChildren();
      const q=search.value.trim().toLowerCase();
      const items=ordered.filter(v=>(filter.value==='all'||filter.value==='included'&&v.included||
        filter.value==='excluded'&&!v.included||filter.value==='risk'&&risk(v))
        &&[v.path,v.role,v.reason,...(v.via||[])].some(t=>String(t||'').toLowerCase().includes(q)));
      label(results,'显示 '+items.length+' / '+ordered.length+' 项');
      let index=0;
      function next(){
        for(const f of items.slice(index,index+40)){
          const row=box(results,'pc-file');
          const meta=box(row,'pc-meta');
          const state=({missing:'缺失',unknown:'未核实',excluded:'排除'})[f.status]||
            (f.included?(isPreview?'将收录':'已收录'):'未收录');
          badge(meta,state,risk(f)?'lc-warn':f.included?'lc-ok':'');
          label(meta,[f.role,f.required?'必要':'可选'].filter(Boolean).join(' · '));
          if(f.status==='ok')label(meta,protectionSize(f.size));
          h('strong','lc-path',f.path,row);
          if(f.reason)explanation(row,f.reason);
          if(f.via?.length)h('p','lc-path','引用来源 · '+f.via.join('、'),row);
          if(f.hash)h('p','lc-path pc-hash','SHA-256 · '+f.hash,row);
        }
        index+=40;
        if(items.length>index){const more=button(results,'查看更多文件',()=>{more.remove();next()})}
      }
      next();
    }
    search.oninput=draw;draw();
    const ops=bottom();button(ops,'关闭',()=>dialog.close());
    if(isPreview){
      const make=button(ops,plan.issues?'保留可用文件':'确认备份',()=>createBackup(plan),'drive',true);
      make.disabled=!(plan.allowed===true||plan.canSavePartial===true)||!plan.ticket||!plan.count||!view.online;
    }
  }
  function createBackup(plan){
    if(locked()||!plan.ticket||!(plan.allowed||plan.canSavePartial)||!plan.count||project!==plan.project||!view.online)return;
    return operate('正在写入副本并回读校验，请勿重复提交…',
      ()=>request('backup',{project:plan.project,ticket:plan.ticket,allowPartial:plan.canSavePartial===true,requestId:crypto.randomUUID()}),async r=>{
        tab='history';await open();
        notify((r.reused?'已复用现有版本':'已创建备份')+' · '+r.count+' 个文件，新增占用 '+protectionSize(r.added)+
          (plan.issues?'。仍有 '+plan.issues+' 项需核对。':'。'),!!plan.issues);
      });
  }
  function verifyVersion(s){
    return operate('正在校验备份文件…',()=>request('verifyBackup',{snapshot:s.id,requestId:crypto.randomUUID()}),async r=>{
      await open();
      notify('已核对副本中的 '+r.count+' 个文件。'+(s.issues?'仍有 '+s.issues+' 项需核对。':'尚未用制作软件重开工程。'),!!s.issues);
    });
  }
  function restoreVersion(s){
    const pane=modal('恢复到新目录');
    h('h3','lc-path',s.name||nameOf(s.project),pane);
    info(pane,'备份时间',protectionTime(s.time));
    info(pane,'版本编号',s.id);
    info(pane,'可用文件',s.count+' 个 · '+protectionSize(s.logical));
    if(s.project==='canvas')explanation(pane,archiveInfo);
    if(s.issues)banner(pane,s.issues+' 项需核对，只能恢复这份备份内的可用文件。');
    explanation(pane,'在「恢复演练」中新建目录，不覆盖原件。本次仅检查导出的文件，未验证应用能否重开工程。');
    const ops=bottom();button(ops,'取消',()=>dialog.close());
    const restore=button(ops,'确认恢复',()=>operate('正在恢复到隔离目录…',
      ()=>request('restoreBackup',{snapshot:s.id,requestId:crypto.randomUUID()}),async r=>{
        await open();notify('');
        const done=modal('文件已恢复');
        info(done,'导出文件',r.count+' 个');info(done,'新目录',r.path);
        if(s.issues)banner(done,'仅恢复可用文件，备份仍有 '+s.issues+' 项需核对。');
        if(r.gitRestored)explanation(done,'已在新目录的「Git 仓库」核对历史、引用和工作树。工作文件单独恢复，未更改原项目。');
        else explanation(done,'未更改原项目。这里只核对了文件，尚未用制作软件打开工程。');
        const ops=bottom();button(ops,'关闭',()=>dialog.close());
        button(ops,'打开恢复目录',()=>locateResult(s),'out',true);
      }),'folder',true);
    restore.disabled=!view.online||s.state==='damaged';
  }
  return {open,select};
}
