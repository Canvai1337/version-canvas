'use strict';
/* 只读发现库与试验备份。文件名和说明只作为文本展示，不执行样本脚本。 */
function libraryEntries(data,filter) {
  const q=filter.query.trim().toLocaleLowerCase();
  const rows=data.projects.filter(p=>Boolean(p.ignored)===Boolean(filter.ignored)
    && (!filter.kind||p.kind===filter.kind)
    && (!filter.multi||p.locations.length>1)
    && (!filter.locked||p.locked)
    && (!q||[p.name,p.kind,p.lastModifiedFile,p.latest,p.id,...(p.keywords||[]),...p.locations,...data.notes.filter(n=>n.project===p.id).map(n=>n.note)]
      .some(t=>String(t||'').toLocaleLowerCase().includes(q))));
  const byName=(a,b)=>a.name.localeCompare(b.name,'zh-CN',{numeric:true});
  return rows.sort((a,b)=>(filter.sort==='count'?b.count-a.count:filter.sort==='name'?0:b.modified-a.modified)||byName(a,b));
}
function libraryRequests(act,params={}){return call('library',{request:{action:act,...params}})}
function singleScanProject(data){
  const scan=data.scan;
  if(scan.state!=='done'||scan.warnings?.length||scan.skipped||!scan.selected?.length)return null;
  const roots=new Set(scan.selected);
  const hits=data.projects.filter(p=>!p.ignored&&p.locations.some(l=>roots.has(l.split('/')[0])));
  if(hits.length!==1||hits[0].missing||hits[0].hasMissingRefs)return null;
  if(libraryMembership(data).some(pair=>[pair.left,pair.right].includes(hits[0].id)))return null;
  return hits[0]
}
function libraryMembership(data){
  const byId=new Map(data.projects.map(p=>[p.id,p]));
  return data.suggestions.filter(s=>s.left!==s.right&&[s.left,s.right].every(id=>byId.has(id)&&!byId.get(id).ignored));
}
function libraryFileType(kind,git){
  if(git)return 'code';
  for(const [pattern,name] of [[/软件|脚本|代码|开发/,'code'],[/建筑|设计图|工程图/,'building'],[/视频|剪辑|影视/,'film'],
    [/三维|模型|3D/i,'cube'],[/Live2D|绘画|图片|图像|插画/i,'image'],[/音乐|声音|音频/,'sound'],[/文档|笔记|文案/,'paper']]){
    if(pattern.test(kind))return name;
  }
  return 'folder';
}
function libraryTime(t){
  if(!Number.isFinite(t)||t<=0)return '时间未知';
  const d=new Date(t*1000);
  return [d.getFullYear(),String(d.getMonth()+1).padStart(2,'0'),String(d.getDate()).padStart(2,'0')].join('.');
}

/* ---------- 独立项目库 ---------- */
(()=>{
  const page=$('library'), nav=$('lcNav'), content=$('lcContent'), header=$('lcHeader'), notice=$('lcNote'), dialog=$('lcDialog');
  const ids=new Map();
  const icons={
    folder:'M2 7V5a2 2 0 0 1 2-2h6l3 3h7a2 2 0 0 1 2 2v11a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V7Zm0 2h20',
    scan:'M8 3H5a2 2 0 0 0-2 2v3m13-5h3a2 2 0 0 1 2 2v3M3 16v3a2 2 0 0 0 2 2h3m8 0h3a2 2 0 0 0 2-2v-3M2 12h20',
    tree:'M6 8v8m0-2c0-4 12 0 12-6M9 5a3 3 0 1 1-6 0 3 3 0 1 1 6 0m12 0a3 3 0 1 1-6 0 3 3 0 1 1 6 0M9 19a3 3 0 1 1-6 0 3 3 0 1 1 6 0',
    check:'M4 3h16a1 1 0 0 1 1 1v16a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1ZM7 12l3 3 7-7',
    library:'M2 7l10-5 10 5-10 5L2 7ZM2 12l10 5 10-5M2 17l10 5 10-5',
    share:'M8 11l8-5M8 13l8 5M9 12a3 3 0 1 1-6 0 3 3 0 1 1 6 0m12 7a3 3 0 1 1-6 0 3 3 0 1 1 6 0m0-14a3 3 0 1 1-6 0 3 3 0 1 1 6 0',
    hidden:'m3 3 18 18m-3-3a10 10 0 0 1-6 2C5 20 1 12 1 12a21 21 0 0 1 5-6m4-2a11 11 0 0 1 2 0c7 0 11 8 11 8l-3 4M9 9a4 4 0 0 0 6 6',
    clock:'M22 12a10 10 0 1 0-20 0 10 10 0 1 0 20 0M12 6v6l4 2',
    shield:'M4 4l8-3 8 3v7q0 7-8 11-8-4-8-11V4Zm4 7 3 3 5-5',
    list:'M3 5h1m0 7H3m0 7h1m4-14h13M8 12h13M8 19h13',
    grid:'M3 3h7v7H3V3Zm11 0h7v7h-7V3Zm0 11h7v7h-7v-7ZM3 14h7v7H3v-7Z',
    search:'M18 10a7.5 7.5 0 1 1-15 0 7.5 7.5 0 1 1 15 0Zm-2 6 5.5 5.5',
    x:'M6 6l12 12M6 18 18 6',arrow:'m9 5 7 7-7 7',out:'M5 19 19 5M7 5h12v12',
    code:'m7 7-5 5 5 5m10-10 5 5-5 5M14 4l-4 16',
    film:'M3 5h18v15H3V5ZM3 10h18M7 5l-3 5m9-5-3 5m9-5-3 5',
    cube:'m12 2 9 5v10l-9 5-9-5V7l9-5ZM3 7l9 5 9-5m-9 5v10',
    image:'M3 4h18v16H3V4Zm0 13 7-7 5 5 3-3 3 3M17 8a1.5 1.5 0 1 1-3 0 1.5 1.5 0 1 1 3 0',
    building:'M2 21h20M4 21V8l10-5v18m0-11h6v11M8 10v1m0 4v1',
    sound:'M3 10v4m4-8v12m5-15v18m5-14v10m4-7v4',
    paper:'M5 3h10l4 4v14H5V3Zm9 0v5h5M9 12h6m-6 4h4',
    drive:'M2 14 5 5h14l3 9v5H2v-5Zm0 0h20m-4 2.5h.5',
    refresh:'M20 9a8 8 0 1 0-1 8M20 4v5h-5',
    lock:'M6 10h12v11H6V10Zm2 0V7a4 4 0 0 1 8 0v3m-4 4v3',
    tasks:'M8 3h8v4H8zM8 5H4v16h16V5h-4M8 14l3 3 5-6',filter:'M3 7h4m4 0h10M3 17h10m4 0h4M11 7a2 2 0 1 1-4 0 2 2 0 1 1 4 0m6 10a2 2 0 1 1-4 0 2 2 0 1 1 4 0',
    canvas:'M3 6h8v6H3zM14 14h7v6h-7zM11 9h4a3 3 0 0 1 3 3v2M6 12v5h4',
    down:'M6 9l6 6 6-6',route:'M5 12h14M8 12c4 0 3-7 7-7h4M8 12c4 0 3 7 7 7h4M6 12a2 2 0 1 1-4 0 2 2 0 1 1 4 0',
    handoff:'M6 4h12v8M6 4v16h6M9 8h6m-6 4h3m2 5h8m-3-3 3 3-3 3',
    panel:'M3 4h18v16H3ZM9 4v16',
    gear:'M9.5 4.8 10 2h4l.5 2.8 2 .9L19 4.3 21.7 8l-2.1 2 .3 2.4 2.1 1.7-1.7 4-2.8-.8-2 1.5L15 22H9l-.5-3.2-2-1.5-2.8.8-1.7-4 2.1-1.7.3-2.4-2.1-2L5 4.3l2.5 1.4ZM15.2 12a3.2 3.2 0 1 1-6.4 0 3.2 3.2 0 1 1 6.4 0',
    flask:'M8 3h8M10 3v6l-6 10q-1 2 2 2h12q3 0 2-2L14 9V3M8 14h8',
    more:'M4 12h.1M12 12h.1M20 12h.1',play:'M7 4v16l13-8Z',back:'M14 5l-7 7 7 7',
    archive:'M3 4h18v5H3ZM5 9v11h14V9M10 13h4',star:'m12 2 3 7 7 .5-5 5 1 7-6-3.5L6 21.5l1-7-5-5L9 9Z',
    pin:'m7 3 10 0-1 7 3 4H5l3-4ZM12 14v8',dot:'M3 12a9 9 0 1 1 18 0 9 9 0 1 1-18 0ZM9 10v3m6-3v3',
    plus:'M4 12h16M12 4v16'
  };
  let data, poll, seq=0, tab='library', compact=false, busy=false, selectedRoots, search,reviewTarget,
    filter={sort:'time',kind:'',query:'',multi:false,locked:false}, detailId='';
  const savedView=()=>{try{return localStorage.libraryView==='list'}catch{return false}};
  compact=savedView();
  const text=(e,v)=>{e.textContent=v;return e};
  function ico(parent,key){
    const svg=el('svg',{class:'lc-icon',viewBox:'0 0 24 24','aria-hidden':'true'},parent);
    el('path',{d:icons[key]},svg);return svg;
  }
  function btn(p,name,action,icon,cls=''){
    const b=h('button','lc-btn '+cls,null,p);b.type='button';b.onclick=action;
    if(icon)ico(b,icon);
    if(name)h('span','',name,b);
    return b;
  }
  function ib(p,name,key,fn){const b=btn(p,null,fn,key,'lc-ib');b.title=name;b.setAttribute('aria-label',name);return b}
  function choice(p,name,pairs,current,change){
    const s=h('select','lc-choice',null,p);s.setAttribute('aria-label',name);
    for(const [key,v] of pairs)h('option','',v,s).value=key;
    s.value=current;s.onchange=()=>change(s.value);return s;
  }
  function label(p,name){return h('span','lc-muted',name,p)}
  function badge(p,value,style=''){return h('span','lc-badge '+style,value,p)}
  function level(p,v){badge(p,({A:'A · 已核实',B:'B · 推测',C:'C · 待核对'})[v]||'待核对',v==='A'?'lc-ok':'lc-warn')}
  function explanation(p,t){return h('p','lc-copy',t,p)}
  function box(p,cls=''){return h('div',cls,null,p)}
  function line(p){return box(p,'lc-line')}
  function section(p,title){const d=box(p,'lc-section');h('h3','',title,d);return d}
  function notify(t,warn=false){
    notice.classList.toggle('lc-warning',warn);notice.hidden=!t;text(notice,t||'');
  }
  function modal(title,drawer=false){
    dialog.className=drawer?'lc-drawer':'';
    dialog.replaceChildren();
    const head=box(dialog,'lc-modalhead');
    h('h2','',title,head).id='lcDialogTitle';
    ib(head,'关闭','x',()=>dialog.close());
    const inside=box(dialog,'lc-modalbody');
    if(!dialog.open)dialog.showModal();
    inside.scrollTop=0;
    return inside;
  }
  function bottom(){return box(dialog,'lc-bottom')}
  function fail(err){
    if(dialog.open){
      let warning=dialog.querySelector('.lc-warning');
      if(!warning){warning=box(dialog,'lc-warning');warning.setAttribute('role','alert')}
      text(warning,String(err));
    }else notify(String(err),true);
  }
  const protection=createProtectionPanel({
    content,dialog,btn,ico,choice,badge,box,line,label,explanation,section,modal,bottom,notify,fail,
    active:()=>tab==='protect'&&!page.hidden,
    locked:()=>busy,
    lock:value=>{busy=value;if(value)page.setAttribute('aria-busy','true');else page.removeAttribute('aria-busy')},
    scan:()=>go('scan'),hasProjects:()=>data.projects.some(v=>!v.ignored),
    location:id=>ids.get(id)?.locations[0]||id
  });
  function taskJump(path=null,taskId=null,options={}){
    if(dialog.open)dialog.close();
    if(typeof openCanvasActivity==='function')return openCanvasActivity(path,taskId,options);
    toGit(true)
  }
  let bootRequest;
  const places=window.canvasPortable?window.createPlaces({modal,btn,box,bottom,line,explanation,dialog,notify,
    registered:async()=>{
      dialog.close();selectedRoots=null;
      go('scan');
      await load();
    }
  }):null;
  const studio=typeof createStudio==='function'?createStudio({page,header,content,nav,ico,btn,ib,label,box,line,dialog,modal,bottom,choice,
    places,
    defer:target=>{bootRequest=target},
    host:$('studioHost'),cmp:$('comparisonHost'),go,taskJump,locked:()=>busy,data:()=>data,protection,detail,clear:()=>notify(''),reload:()=>load()}):null;
  async function load(action='library',extra={},message=''){
    if(busy)return;
    const mutating=action!=='library';
    const request=++seq;
    if(mutating){
      busy=true;page.setAttribute('aria-busy','true');
      if(dialog.open)dialog.inert=true;
    }
    clearTimeout(poll);
    try{
      const next=await libraryRequests(action,extra);
      if(request!==seq)return;
      if(!Array.isArray(next.projects)||!next.scan)throw Error('未能读取项目库。请重新检查。');
      if(!mutating&&studio?.active()&&data)return;
      if(studio)await studio.hydrate(next);
      if(request!==seq)return;
      const previous=data;
      data=next;ids.clear();for(const v of data.projects)ids.set(v.id,v);
      if(mutating&&dialog.open)dialog.close();
      if(!previous&&!data.projects.length)tab='scan';
      const completed=previous?.scan.state==='running'&&data.scan.state==='done';
      const interrupted=previous?.scan.state==='running'&&data.scan.state==='failed';
      if(action==='discover'||action==='resumeScan'||action==='pauseScan'||action==='cancelScan')tab='scan';
      if(previous?.scan.state!=='running'||completed||interrupted||mutating)notify(message||'');
      if(tab==='scan'&&data.scan.state==='done'&&action!=='watchLibrary'&&(completed||action==='discover'||action==='resumeScan')){
        notify(places?'':'整理完成。可在项目库查看版本线索。')
      }
      if(interrupted)notify('本轮整理中断，已有索引保留。请查看下方提示。',true);
      if(!previous&&studio){
        const restore=window.canvasWaking?await call('recall_window').catch(()=>null):null;
        if(bootRequest){studio.navigate(bootRequest.id,bootRequest);bootRequest=null;return}
        if(studio.recall(restore))return;
        if(studio.start())return
      }
      if(!mutating&&previous&&studio?.active())return;
      render(true);
    }catch(e){if(request===seq)fail(e)}
    finally{
      if(mutating){dialog.inert=false;busy=false;page.removeAttribute('aria-busy')}
      if(seq===request&&!page.hidden&&data?.scan.state==='running')
        poll=setTimeout(()=>load(),850);
    }
  }
  function go(target,pair){
    if(busy)return;
    reviewTarget=target==='review'&&pair?.left&&pair?.right?{left:pair.left,right:pair.right}:null;
    if(dialog.open)dialog.close();
    tab=target;filter.query='';filter.kind='';filter.multi=filter.locked=false;
    content.scrollTop=0;notify('');render();
  }
  function toGit(tasks=false){
    if(studio)return studio.navigate(tasks?'tasks':'canvas')
  }
  function layoutNav(){
    nav.replaceChildren();
    const button=(where,name,icon,n)=>{
      const b=btn(nav,name,()=>go(where),icon,'lc-navbtn');
      b.setAttribute('aria-current',String(tab===where));
      if(n)h('small','',String(n),b);
    };
    button('library','项目库','library');
    button('review','目录关联','check');
    button('shared','共享素材','share',data.shared.length);
    button('protect','备份与恢复','shield');
    button('hidden','已忽略','hidden',data.projects.filter(v=>v.ignored).length);
    button('log','整理记录','clock');
    h('hr','',null,nav);
    button('scan','发现与整理','scan');
    const foot=box(nav,'lc-foot');
    const safe=box(foot,'lc-safe');ico(safe,'shield');h('strong','','独立试用',safe);
    explanation(foot,'仅用模拟项目，备份和恢复留在试用目录。');
    h('hr','',null,foot);
    btn(foot,'Git 画布',()=>toGit(),'tree','lc-navbtn');
    const tasks=btn(foot,'任务与存档',()=>toGit(true),'list','lc-navbtn');
    tasks.title='进入星屿便签任务面板（Ctrl+J）';
  }
  function render(automatic=false){
    if(!data)return;
    if(studio?.render(tab,automatic))return;
    const pos=content.scrollTop;
    const focusing=search&&document.activeElement===search;
    const caret=focusing&&search.selectionStart;
    if(!studio)layoutNav();
    const title=({library:'项目库',scan:'发现与整理',review:'目录关联',shared:'共享素材',protect:'备份与恢复',hidden:'已忽略',log:'整理记录'})[tab];
    if(!studio)text($('lcRoute'),'我的项目   /   '+title);
    header.replaceChildren();
    const top=box(header,'lc-header');
    h('h2','',title,top);
    if(tab==='library'||tab==='hidden'){
      const area=h('label','lc-search',null,top);ico(area,'search');
      search=h('input','',null,area);search.type='search';search.placeholder='搜索项目、目录或文件';search.setAttribute('aria-label',search.placeholder);
      search.value=filter.query;
      search.oninput=()=>{filter.query=search.value;content.scrollTop=0;grid()};
      const switcher=box(top,'lc-switch');
      for(const [id,name] of [['grid','卡片视图'],['list','列表视图']]){
        const b=ib(switcher,name,id,()=>{compact=id==='list';try{localStorage.libraryView=id}catch{}render()});
        b.setAttribute('aria-pressed',String(compact===(id==='list')));
      }
      const filters=box(header,'lc-filters');
      for(const [key,name] of [['all','全部项目'],['multi','多目录'],['locked','已锁定']]){
        const active=(key==='all'?!filter.multi&&!filter.locked:filter[key]);
        const b=btn(filters,key==='all'&&tab==='hidden'?'全部忽略':name,()=>{filter.multi=key==='multi';filter.locked=key==='locked';render()},null,'lc-tab');
        b.setAttribute('aria-pressed',String(active));
      }
      const kinds=[...new Set(data.projects.map(v=>v.kind))].sort();
      if(!kinds.includes(filter.kind))filter.kind='';
      choice(filters,'项目类型',[['','全部类型'],...kinds.map(k=>[k,k])],filter.kind,v=>{filter.kind=v;grid()});
      choice(filters,'排列方式',[['time','最近更新'],['name','按名称'],['count','文件数量']],filter.sort,v=>{filter.sort=v;grid()});
      label(filters,'').id='lcCount';
      grid();
      if(focusing){search.focus();search.setSelectionRange(caret,caret)}
    }else{
      content.replaceChildren();
      ({scan:scanPage,review:reviewPage,shared:sharedPage,protect:protection.open,log:logPage})[tab]();
    }
    ib(top,'刷新当前页','refresh',()=>load());
    if(tab!=='scan')btn(top,data.scan.state==='running'?'查看扫描':'发现项目',()=>go('scan'),'scan','lc-primary');
    content.scrollTop=pos;
  }
  function empty(title,desc,action){
    const d=box(content,'lc-empty');ico(d,'folder');h('h3','',title,d);explanation(d,desc);
    if(action)btn(d,'发现项目',()=>go('scan'),'scan','lc-primary');
  }
  function artwork(p,v){
    const type=libraryFileType(v.kind,v.git);
    const art=box(p,'lc-art lc-'+type);art.setAttribute('aria-hidden','true');
    h('i','lc-artpaper',null,art);h('i','lc-artcover',null,art);ico(art,type);
  }
  function grid(){
    const items=libraryEntries(data,{...filter,ignored:tab==='hidden'});
    text($('lcCount'),items.length+' 项');content.replaceChildren();
    if(!items.length){
      if(filter.query||filter.kind||filter.multi||filter.locked)return empty('没有匹配的项目','试试其他名称或清除筛选条件。');
      return tab==='hidden'?empty('没有忽略的项目','被忽略的项目只在这里显示，随时可恢复。'):empty('从模拟目录开始','先选择一组目录，建立只读项目索引。',true);
    }
    const list=box(content,'lc-projects'+(compact?' lc-list':''));
    for(const v of items){
      const b=btn(list,null,()=>detail(v.id),null,'lc-project');
      artwork(b,v);
      const inf=box(b,'lc-summary');
      const name=line(inf);h('strong','lc-cut',v.name,name);if(v.locked)ico(name,'lock');
      const meta=line(inf);label(meta,v.kind+' · '+v.count+' 个文件');
      if(v.missing||v.hasMissingRefs)badge(meta,v.missing?'位置离线':'依赖待核对','lc-warn');else if(v.level==='A')badge(meta,'A · 已核实','lc-ok');else level(meta,v.level);
      const loc=label(inf,v.locations.join(' · '));loc.classList.add('lc-cut');loc.title=loc.textContent;
      const stamp=label(b,libraryTime(v.modified));stamp.classList.add('lc-stamp');
      b.title=v.name+' · '+v.locations.join('、')+' · 最近修改 '+libraryTime(v.modified)+'（非验收时间）';
    }
  }
  function scanPage(){
    const s=data.scan,live=s.state==='running',awaiting=s.state==='paused',active=live||awaiting;
    if(active||!selectedRoots)selectedRoots=new Set(active?s.selected:(s.selected?.length?s.selected:data.roots));
    const intro=box(content,'lc-intro');
    const copy=box(intro,'lc-introtext');
    const single=places&&studio&&singleScanProject(data);
    if(single){
      intro.classList.add('lc-scan-ready');
      const status=box(copy,'lc-scan-ok');ico(status,'check');h('span','','已更新项目索引',status);
      h('h3','lc-cut',single.name,copy).title=single.name;
      const where=single.locations.join('、');
      const details=[single.kind,single.count+' 个文件',where===single.name?'原件留在原处':where];
      const summary=h('p','lc-copy lc-cut',details.join(' · '),copy);summary.title=where;
      const links=box(copy,'pl-actions');
      const open=btn(links,'打开画布',()=>studio.navigate('canvas',{project:single.id}),'canvas','lc-primary lc-open-canvas');
      open.dataset.project=single.id;
      open.setAttribute('aria-label','在画布打开 '+single.name);
      btn(links,'查看项目库',()=>go('library'),'library');
      places.sketch(intro)
    }else{
      h('h3','',active?(awaiting?'已暂停，进度已保留':'正在整理项目'):s.state==='done'?'已更新项目索引':s.state==='failed'?'本轮扫描中断':'添加已有项目',copy);
      explanation(copy,places?'只读索引文件和版本线索。原文件留在原处，无 Git 的目录不会自动建仓。':'只读查看本试用版的“发现样本”。只建立索引，不移动原件，不给旧项目创建 Git。');
      if(places){if(!active)places.actions(copy)}
      else{const dir=label(copy,data.root);dir.classList.add('lc-cut');dir.title=data.root;}
      const graphic=box(intro,'lc-fan');for(const k of ['code','film','image'])artwork(graphic,{kind:({code:'软件',film:'视频',image:'图片'})[k]});
    }
    if(s.state!=='idle'){
      const report=box(content,'lc-result');
      const row=line(report);
      h('strong','',live||awaiting?'扫描进度':s.state==='failed'?'扫描未完成':'最近一次整理',row);
      if(active)label(row,'已检查 '+s.visited+' · 排队 '+s.remaining);
      else if(s.finished)label(row,new Date(s.finished*1000).toLocaleString('zh-CN'));
      if(active){
        const progress=h('progress','lc-progress',null,report);
        progress.setAttribute('aria-label','当前扫描进度');
        if(s.visited+s.remaining){progress.max=s.visited+s.remaining;progress.value=s.visited}
      }
      const counts=line(report);
      for(const [name,count] of [['已索引',data.projects.filter(p=>!p.ignored).length],['版本线索',libraryMembership(data).length],['共享素材',data.shared.length],['本轮跳过',s.skipped||0]]){
        label(counts,name);h('strong','',count,counts);
      }
      const actions=single?null:line(report);
      if(active){
        btn(actions,awaiting?'继续整理':'暂停扫描',()=>load(awaiting?'resumeScan':'pauseScan'),null,'lc-primary');
        btn(actions,'取消本轮',()=>load('cancelScan',{},'已取消本轮，保留已有索引。'));
      }else if(single){
        places.actions(report,true)
      }else{
        btn(actions,'查看项目库',()=>go('library'),'library','lc-primary');
        if(libraryMembership(data).length)btn(actions,'查看目录关联',()=>go('review'),'check');
      }
      if(s.warnings?.length){
        const boxWarn=h('details','lc-warnings',null,report);
        h('summary','','查看未扫描项与提示（'+s.warnings.length+'）',boxWarn);
        for(const warning of s.warnings)explanation(boxWarn,warning);
      }
      if(active)return;
    }
    if(places&&!data.roots.length)return;
    const group=section(content,'选择本轮扫描范围');
    explanation(group,'只更新勾选的目录。未选目录保留上次记录。');
    const folderRows=box(group,'lc-roots');
    const hints={'工作盘':'制作工程和软件仓库','旧档盘':'历史版本和工作树','下载区':'散落的源件与文档'};
    for(const root of data.roots){
      const row=h('label','lc-root',null,folderRows);
      const control=h('input','',null,row);control.type='checkbox';control.checked=selectedRoots.has(root);
      ico(row,'drive');
      const t=box(row);h('strong','lc-cut',root,t).title=root;
      const where=label(t,places?data.paths?.[root]||'已登记目录':hints[root]||'模拟目录');
      if(places){where.title=where.textContent;where.classList.add('lc-cut')}
      control.onchange=()=>{if(control.checked)selectedRoots.add(root);else selectedRoots.delete(root);start.disabled=!selectedRoots.size};
    }
    if(!data.roots.length)explanation(group,'没有可用的模拟目录。检查原位置后再刷新。');
    const actions=line(group);
    const start=btn(actions,s.state==='done'?'重新扫描':'开始整理',()=>load('discover',{roots:data.roots.filter(root=>selectedRoots.has(root))},'正在建立索引…'),'scan','lc-primary');
    start.disabled=!data.roots.some(r=>selectedRoots.has(r));
    label(actions,'自动跳过敏感文件、缓存和目录联接。');
    const watch=box(content,'lc-result');
    const wc=line(watch);h('strong','','日常复查',wc);
    const enabled=data.watched?.length>0;
    badge(wc,enabled?'已开启':'已关闭',enabled?'lc-ok':'');
    btn(wc,'设置范围',watchDialog);
    explanation(watch,enabled?'每 5 分钟复查 '+data.watched.join('、')+'。':'本轮扫描不会自动开启长期复查。');
  }
  function watchDialog(){
    const panel=modal('日常复查范围');
    explanation(panel,'每 5 分钟只读复查以下已选目录。取消全部勾选并保存即可关闭。');
    const picked=new Set(data.watched);
    for(const root of data.roots){
      const row=h('label','lc-root',null,panel);
      const c=h('input','',null,row);c.type='checkbox';c.checked=picked.has(root);
      h('strong','',root,row);
      c.onchange=()=>{if(c.checked)picked.add(root);else picked.delete(root)};
    }
    const ops=bottom();btn(ops,'取消',()=>dialog.close());
    btn(ops,'保存范围',()=>load('watchLibrary',{roots:data.roots.filter(r=>picked.has(r))},'已更新日常复查设置。'),null,'lc-primary');
  }
  function reviewPage(){
    let pairs=libraryMembership(data);
    if(!pairs.length)return empty('暂无版本线索','同名目录默认保持独立。明确的版本或副本线索会保留在这里。');
    if(reviewTarget){
      const focused=pairs.find(p=>p.left===reviewTarget.left&&p.right===reviewTarget.right);
      const top=line(content);
      explanation(top,focused?'这两个目录已分开保留，可按需调整归属。':'这组目录已处理或发生变化，请重新选择。');
      btn(top,'查看全部 '+pairs.length+' 组',()=>go('review'));
      if(!focused)return;
      pairs=[focused]
    }else if(data.suggestionsTruncated){
      explanation(content,'当前仅展示前 300 条线索，同名目录已自动分开。')
    }
    explanation(content,'核对相似目录。只改变项目库的归属，不合并 Git、不移动原文件。');
    function draw(pair){
      const group=box(content,'lc-result');
      const top=line(group);level(top,pair.level);
      explanation(top,pair.reason);
      const duo=box(group,'lc-duo');
      const a=ids.get(pair.left),b=ids.get(pair.right);
      for(const item of [a,b]){
        const button=btn(duo,null,()=>detail(item.id),null,'lc-pair');
        ico(button,libraryFileType(item.kind,item.git));
        const info=box(button,'lc-summary');
        h('strong','lc-cut',item.name,info);
        label(info,item.locations.join('、')).classList.add('lc-cut');
        button.title=item.locations.join('、');
        ico(button,'arrow');
      }
      const actions=line(group);
      btn(actions,'保持独立',()=>change(a,'dismiss',b));
      btn(actions,'归为同一项目',()=>change(a,'merge',b),null,'lc-primary');
    }
    let shown=0;
    function more(){
      for(const pair of pairs.slice(shown,shown+24))draw(pair);
      shown+=24;
      if(shown<pairs.length){
        const next=btn(content,'继续查看 · 还剩 '+(pairs.length-shown)+' 组',()=>{next.remove();more()})
      }
    }
    more()
  }
  function sharedPage(){
    if(!data.shared.length)return empty('还没有共享素材','整理多个项目后，这里会列出重复使用的素材。');
    explanation(content,'同一素材在不同项目中的位置。这里只展示引用线索，不会清理副本。');
    for(const item of data.shared){
      const group=box(content,'lc-result'),row=line(group);
      ico(row,'share');h('strong','lc-titlecut',item.paths[0]?.split(/[\\/]/).at(-1)||'共享素材',row);label(row,fmt(item.size));
      const links=line(group);
      for(const id of item.projects)if(ids.has(id))btn(links,ids.get(id).name,()=>detail(id),'folder');
      for(const path of item.paths)h('p','lc-path',path,group);
    }
  }
  function logPage(){
    if(!data.log.length)return empty('还没有整理记录','扫描和手动纠正后，可以回到这里核对。',true);
    for(const e of [...data.log].sort((a,b)=>b.time-a.time)){
      const boxLine=box(content,'lc-event');ico(boxLine,'clock');
      label(boxLine,new Date(e.time*1000).toLocaleString('zh-CN'));
      h('span','',e.summary,boxLine);
    }
  }
  async function detail(id){
    detailId=id;
    const pending=modal('项目详情',true);
    explanation(pending,'正在读取项目线索…');
    try{
      const d=await libraryRequests('detail',{project:id});
      if(!dialog.open||id!==detailId)return;
      const v=d.project;
      const panel=modal(v.name,true);
      const tags=line(panel);badge(tags,v.kind);level(tags,v.level);
      if(v.git)badge(tags,'Git');
      if(v.ignored)badge(tags,'已忽略');
      if(v.locked)badge(tags,'已锁定','lc-ok');
      if(v.missing||v.hasMissingRefs)badge(tags,v.missing?'位置离线':'依赖待核对','lc-warn');
      const actions=line(panel);
      btn(actions,'备份与恢复',()=>{protection.select(v.id);go('protect')},'shield','lc-primary');
      if(v.ignored)btn(actions,'恢复显示',()=>change(v,'restore'));
      else{
        btn(actions,'改名',()=>change(v,'rename'));
        btn(actions,'关联项目',()=>change(v,'merge'),null,'');
        btn(actions,'添加备注',()=>change(v,'note'));
        btn(actions,'忽略',()=>change(v,'ignore'));
      }
      if(v.locked)explanation(panel,'已保留人工纠正。后续扫描不会自动覆盖已锁定的归属。');
      const places=section(panel,'关联位置 · '+d.locations.length);
      for(const loc of d.locations){
        const row=box(places,'lc-place');
        h('strong','lc-path',loc.path,row);
        const buttons=line(row);
        label(buttons,loc.missing?'离线':loc.kind);
        if(!loc.missing)btn(buttons,'打开目录',()=>libraryRequests('reveal',{location:loc.path}).catch(fail),'out');
        if(!v.ignored&&d.locations.length>1)btn(buttons,'拆分',()=>change(v,'split',null,loc.path));
        if(loc.git)h('div','lc-copy','Git · '+loc.git,row);
        for(const proof of loc.evidence||[])h('div','lc-copy',proof,row);
      }
      const notes=section(panel,'归属与建议');
      if(!d.notes.length)explanation(notes,'尚未记录人工决定或工具建议。');
      for(const note of d.notes){
        const row=box(notes,'lc-place');
        label(row,(note.source==='user'?'用户记录':'工具建议')+' · '+libraryTime(note.time));
        h('div','lc-path',note.note,row);
      }
      const history=section(panel,'版本线索 · '+d.history.length);
      explanation(history,'A 表示存在文件证据，B 表示关系推测，C 表示未核实。按修改时间查看，不推断定稿或验收。');
      const q=h('input','lc-field',null,history);q.placeholder='筛选文件名、路径、版本';q.type='search';q.setAttribute('aria-label',q.placeholder);
      const results=box(history,'lc-history');
      const entries=[...d.history].sort((a,b)=>b.modified-a.modified);
      function renderHistory(){
        const words=q.value.trim().toLocaleLowerCase();
        const filtered=entries.filter(v=>[v.name,v.path,v.version,v.role].some(t=>String(t||'').toLocaleLowerCase().includes(words)));
        results.replaceChildren();
        if(!filtered.length)explanation(results,'没有匹配的文件线索。');
        let shown=0;
        function next(){
          for(const f of filtered.slice(shown,shown+40)){
            const item=box(results,'lc-item');
            const stats=line(item);label(stats,libraryTime(f.modified));level(stats,f.level);
            if(f.missing)badge(stats,'缺件','lc-warn');else label(stats,fmt(f.size));
            h('strong','lc-path',f.name,item);
            label(item,[f.role,f.version].filter(Boolean).join(' · '));
            h('p','lc-path',f.path,item);
            if(f.evidence)explanation(item,f.evidence);
          }
          shown+=40;
          if(shown<filtered.length){const more=btn(results,'继续查看',()=>{more.remove();next()})}
        }
        next();
      }
      q.oninput=renderHistory;renderHistory();
    }catch(e){if(dialog.open&&detailId===id)fail(e)}
  }
  function change(v,op,other,location){
    const title=({merge:'关联到同一项目',dismiss:'保持独立',split:'拆分为独立项目',ignore:'忽略项目',restore:'恢复显示',rename:'更改项目名',note:'添加项目备注'})[op];
    const body=modal(title);
    const form=h('form','lc-form',null,body);
    const source=box(form,'lc-place');h('strong','',v.name,source);
    h('p','lc-path',location||v.locations.join('、'),source);
    let target=other?.id,field;
    if(op==='merge'||op==='dismiss'){
      if(other){
        const right=box(form,'lc-place');h('strong','',other.name,right);
        h('p','lc-path',other.locations.join('、'),right);
      }else{
        const list=[['','请选择要关联的项目'],...data.projects.filter(p=>p.id!==v.id&&!p.ignored).map(p=>[p.id,p.name+' · '+p.locations[0]])];
        const combo=choice(form,'目标项目',list,'',value=>{target=value});
        combo.required=true;
      }
    }
    if(op==='rename'||op==='note'){
      field=h('input','lc-field',null,form);field.type='text';field.required=true;field.maxLength=op==='rename'?64:150;
      field.placeholder=op==='rename'?'新项目名称':'请简短说明依据，不填敏感内容';field.setAttribute('aria-label',field.placeholder);
      if(op==='rename')field.value=v.name;
      field.focus();field.select();
    }
    const desc={merge:'把第二项归入第一项。仅修改项目索引，不合并 Git；需要时可以拆分目录。',dismiss:'两个项目保持独立，后续扫描不再自动合并。',split:'将这个目录从当前分组移出，原文件仍在原处。',ignore:'从项目库隐藏，之后可以在已忽略中恢复。',restore:'重新在项目库显示这个项目。',rename:'只更改项目库中的名称，原文件夹保持原名。',note:'在项目档案中保留一条用户记录，不修改工程。'};
    explanation(form,desc[op]);
    const base=bottom();btn(base,'取消',()=>dialog.close());
    const confirm=btn(base,title,()=>form.requestSubmit(),null,'lc-primary');
    form.onsubmit=e=>{
      e.preventDefault();
      if(field&&!field.value.trim())return fail('请填写有效内容。');
      const request={op,project:v.id};
      if(field)request[op==='rename'?'name':'note']=field.value.trim();
      if(target)request.other=target;
      if(location)request.location=location;
      confirm.disabled=true;
      load('organize',request,'已更新项目索引，原件未变。').finally(()=>{confirm.disabled=false});
    };
  }
  dialog.oncancel=e=>{if(busy)e.preventDefault()};
  dialog.onclose=()=>{detailId=''};
  window.addEventListener('keydown',e=>{
    if(page.hidden)return;
    if(dialog.open||document.querySelector('dialog[open]'))return;
    if(studio?.keys(e))return;
    if(e.ctrlKey&&!e.altKey){
      const k=e.key.toLocaleLowerCase();
      if(k==='j'){e.preventDefault();e.stopImmediatePropagation();taskJump()}
      if(k==='f'&&['library','hidden'].includes(tab)){e.preventDefault();e.stopImmediatePropagation();search?.focus()}
      if(k==='b'){e.preventDefault();e.stopImmediatePropagation();page.classList.toggle('lc-slim')}
    }
    if(['ArrowLeft','ArrowRight','Escape','Enter','+','-','Home','End'].includes(e.key)&&!e.target.matches('button,input,select,textarea'))e.stopPropagation();
  },true);
  window.addEventListener('canvas-open-tasks',e=>{
    if(document.querySelector('dialog[open]'))return;
    const target={id:'tasks',path:e.detail?.path};
    if(!data)bootRequest=target;
    else if(studio)studio.navigate('tasks',target);else taskJump()
  });
  // Dot 发起扫描后只查索引序号；不打断正在填的表单。
  if(typeof setInterval==='function')setInterval(async()=>{
    if(page.hidden||document.hidden||busy||document.querySelector('dialog[open]')||!data||data.scan.state==='running')return;
    if(studio?.checkPending)await studio.checkPending();
    if(studio?.active()||busy||document.querySelector('dialog[open]'))return;
    const current=seq;
    try{const stamp=await libraryRequests('libraryStamp');
      if(current===seq&&!busy&&!studio?.active()&&!document.querySelector('dialog[open]')&&stamp!==data.stamp)load();
    }catch{/* 手动刷新显示连接错误 */}
  },3000);
  window.addEventListener('focus',()=>{
    if(page.hidden||busy||dialog.open||!data||document.querySelector('dialog[open]'))return;
    if(!studio)load();else if(!studio.active())studio.syncPending()
  });
  if(typeof canvasSettings!=='undefined')canvasSettings.bind({
    refresh:(next,prev)=>studio?.preferences(next,prev),
    navigate:target=>studio?.navigate(target,{tab:target==='tasks'?'options':undefined,fromSettings:true}),
    openSettings:which=>{
      studio?.navigate('settings',{tab:which})
    }
  });
  window.addEventListener('canvas-park',e=>{
    if(!studio||!data||busy||busyCalls||working||dr||scanning||flying||document.querySelector('dialog[open],[aria-busy=true],.ac-form,#comparisonHost:not([hidden])'))return;
    if(Array.from(document.querySelectorAll('audio,video')).some(m=>!m.paused&&!m.ended))return;
    const state=studio.park();
    if(state)window.__TAURI__.core.invoke('park_window',{id:e.detail,state}).catch(()=>{})
  });
  const again=btn(content,'刷新项目库',()=>load(),'refresh');again.id='lcRetry';
  btn(content,'返回 Git 画布',()=>toGit(),'tree');
  load();
})();
