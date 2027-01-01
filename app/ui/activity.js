'use strict';
/* 任务界面只对当前选中的试验目录发请求。不从文件变化猜测执行者或完成状态。 */
const taskState = t => ({run:'进行中', done:'已完成', ask:'等待继续', stop:'已中断', error:'出错'}[t.state] || '未确认');
const archiveState = t => ({unsaved:'未存档',partial:'部分已存',saved:'已存档',blocked:'已拦截'}[t.archive] ||
  (t.commit ? (t.remaining?.length?'部分已存':'已存档') : '未存档'));
const protectionState = t => ({none:'未保护',local:'本地 Git',partial:'部分保护'}[t.protection] || '待核对');
const acceptanceState = t => ({pending:'待验收',accepted:'已验收',rejected:'未通过'}[t.acceptance] || '未验收');
const decisionNames = {continue:'继续方向', alternative:'保留备选', hold:'搁置', resume:'重启意向', note:'备注', accept:'验收通过', reject:'验收未通过'};
const actionNames = {save:'正式存档',preview:'预览',fork:'独立开线',start:'登记任务',finish:'更新任务',decision:'记录决定',progress:'进度回报',mode:'存档设置',pause:'暂停设置'};
const taskFiles = text => [...new Set(text.split(/\r?\n/).map(x=>x.trim().replaceAll('\\','/')).filter(Boolean))];
const taskMode = s => s.paused ? '写入已暂停' : s.mode === 'C' ? '画布统一执行' : '只读建议';
function taskHint(t, status) {
  const question=status?.waiting?.find(v=>v.id===t.id)?.question;
  if(t.state==='ask'&&question)return question+' 请回到发起任务的工具答复。';
  if(t.commit && t.remaining?.length) return '以下文件当时未归档，不在本次验收范围内。请核对后从画布手动存档。';
  if(t.commit) return '已关联实际存档，不重复提交。';
  if(t.archive==='blocked') return '上次操作未完成。请先核对文件和拦截原因。';
  if(t.state==='run'||t.state==='ask')
    return '请在当前工作树保存文件，再完成任务。登记前已有的改动不会自动纳入。';
  if(t.state!=='done') return '现场已保留。未完成的工作不会通过任务入口存档。';
  if(t.base && (status.head!==t.base || status.branch!==t.branch)) return '起点或支线已经变化。请先核对现有存档，不自动提交。';
  if(status.paused) return '任务提交和开线已暂停，仍可查看任务和改动。';
  if(!status.dirty.length) return '暂无未存的改动。若刚改过文件，请做一次本地检查。';
  return '先核对归属和文件内容。只预览本任务可纳入的改动，不会直接提交。';
}
async function activityRequest(path,action,params={}) {
  const request={...params,path,action};
  if(!['status','refresh','reconcile'].includes(action))request.requestId=crypto.randomUUID();
  try{return await call('activity',{request})}
  catch(e){
    const reason=String(e?.reason || e?.message || e);
    if(request.requestId){
      const error=Error(reason.includes(request.requestId)?reason:reason+'　请求编号 '+request.requestId);
      error.checkLog=true;
      throw error;
    }
    throw e;
  }
}

// 任务页在同一工作区内切换目录，不切换 Git 分支，也不依赖隐藏画布的选择。
function openCanvasActivity(path=null,taskId=null,options={}){
  return taskPane.open(path,taskId,options);
}

const taskPane=(() => {
  const page=$('activity'), body=$('activityBody'), tools=$('activityTools');
  const note=$('activityNote'), project=$('activityProject'), scope=$('activityScope');
  const check=$('bRefreshActivity'), close=$('bCloseActivity');
  const selector=h('label','ac-worktree');
  h('span','','工作树',selector);
  const tree=h('select','',null,selector);
  tree.setAttribute('aria-label','选择工作树');
  check.before?.(selector);
  close.hidden=true;
  const short=sha=>sha?.slice(0,8)||'无存档';
  const time=sec=>sec?new Date(sec*1000).toLocaleString('zh-CN',{month:'numeric',day:'numeric',hour:'2-digit',minute:'2-digit',hour12:false}):'暂未检查';
  const agents=['用户','Codex','Claude Code','Dot','Antigravity','DeepSeek Harness'];
  const leaf=p=>p.split(/[\\/]/).at(-1);
  const folderLabel=globalThis.canvasPortable?'打开工作目录':'打开试验目录';
  const tabs=['tasks','changes','alerts','decisions','events','options'];
  const treeTitles=new Map();
  let path, data, selected, tab, target, returnFocus, busy=false, recheck=false;
  let active=false, changed=false, paths=[], query='',decisionId=null;
  function showTrees(list){
    paths=[...new Set(list)];
    treeTitles.clear();
    tree.replaceChildren();
    if(!paths.includes(path)){
      const stale=h('option','',path==null?'请选择工作树':'请重新选择工作树',tree);
      stale.value='';stale.disabled=true;
    }
    const names=new Map(),suffixes=new Map();
    const suffix=dir=>dir.split(/[\\/]/).slice(-2).join(' / ');
    for(const dir of paths){
      names.set(leaf(dir),(names.get(leaf(dir))||0)+1);
      suffixes.set(suffix(dir),(suffixes.get(suffix(dir))||0)+1)
    }
    for(const dir of paths){
      const title=names.get(leaf(dir))===1?leaf(dir):suffixes.get(suffix(dir))===1?suffix(dir):dir;
      treeTitles.set(dir,title);
      const option=h('option','',title,tree);
      option.value=dir;option.title=dir;
    }
    tree.value=paths.includes(path)?path:'';
    tree.title=path||'选择工作树';
    selector.hidden=!target||!paths.length;
  }
  async function checkTarget(){
    if(!target){
      if(path!==repo?.path)throw Error('项目已切换，请重新打开任务页。');
      return;
    }
    const listing=await call('activity',{request:{action:'projects'}});
    // 未指定工作树时仅选练习仓。指定树或任务缺失时不能悄悄回到主线。
    if(path==null)path=globalThis.canvasPortable?null:listing.paths.find(p=>leaf(p)==='星屿便签')||null;
    showTrees(listing.paths);
    if(!path&&globalThis.canvasPortable)throw Error(paths.length?'请选择要查看的工作树。':'先在项目画布连接 Git 历史，再登记存档任务。');
    if(!path||!paths.includes(path))throw Error('指定工作树已离线或未登记，请核对项目位置。');
  }
  function say(text='',error=false) {
    note.replaceChildren();note.hidden=!text;note.textContent=text;note.className=error?'ac-error':'';
  }
  function resumeForm(){
    const f=body.querySelector('.ac-form');
    const field=f?.lastField||body.querySelector('[data-focus]');
    if(!field||!body.contains(field))return false;
    const {selectionStart,selectionEnd,selectionDirection,scrollTop,scrollLeft}=field;
    field.focus({preventScroll:true});
    if(Number.isInteger(selectionStart))field.setSelectionRange(selectionStart,selectionEnd,selectionDirection);
    field.scrollTop=scrollTop;field.scrollLeft=scrollLeft;
    field.scrollIntoView?.({block:'nearest',inline:'nearest'});
    return true
  }
  function mayChange(){
    if(!active)return true;
    if(busy){
      say('正在处理当前请求，请稍后再切换。',true);return false;
    }
    if(!changed)return true;
    say('这次填写还没有提交。');
    note.className='ac-draft';
    const keep=go2('继续编辑',()=>{
      say();resumeForm();
    },note,'go');
    go2('放弃本次填写',()=>{changed=false;changeTab(tab)},note);
    keep.focus({preventScroll:true});
    return false;
  }
  function leave(){
    if(!active)return true;
    if(!mayChange())return false;
    active=false;page.hidden=true;data=null;target=null;returnFocus=null;path=null;
    tools.replaceChildren();body.replaceChildren();say();showTrees([]);
    return true;
  }
  function back(){
    const previous=target,trigger=returnFocus;
    if(!leave())return;
    if(trigger?.isConnected)trigger.focus({preventScroll:true});
    previous?.onClose?.();
  }
  function switchTree(next, taskId=null){
    if(!active||!mayChange())return;
    if(!next||!paths.includes(next))return say('此工作树已不可用，请重新检查。',true);
    path=next;data=null;selected=taskId;decisionId=null;query='';recheck=false;
    tab=taskId?'tasks':tab;
    showTrees(paths);loading();
    return run(()=>read());
  }
  tree.onchange=()=>{
    const next=tree.value;
    tree.value=paths.includes(path)?path:'';
    if(next!==path)return switchTree(next);
  };
  function loading(){
    body.replaceChildren();tools.replaceChildren();say();
    project.textContent='正在读取…';scope.textContent=scope.title=path||(globalThis.canvasPortable?'请选择工作树':'星屿便签');
  }
  function message(box,text) {return h('p','ac-note',text,box)}
  function openFolder(){
    return run(async()=>{
      await checkTarget();
      await call('show',{path,file:''});
    });
  }
  function row(box) {return h('div','ac-actions',null,box)}
  function label(box,key,value) {
    const line=h('div','ac-item',null,box);
    h('span','ac-note',key,line);
    h('span','',value,line);
  }
  function fileList(box,files) {
    const list=h('ul','ac-files',null,box);
    for(const f of files)h('li','',f,list);
  }
  function field(box,key,tag='input') {
    const label=h('label','ac-field',key,box),input=h(tag,'',null,label);
    if(tag==='input')input.type='text';
    return input;
  }
  function agentField(box) {
    const select=field(box,'执行者','select');
    for(const name of agents)h('option','',name,select);
    return select;
  }
  function card(container,title) {
    const box=h('section','ac-card',null,container);
    if(title)h('h3','',title,box);
    return box;
  }
  // 串行处理。写入成功与刷新失败要分开反馈，避免用户重复执行。
  async function run(fn) {
    if(busy||!active)return;
    busy=true;say();
    page.setAttribute('aria-busy','true');
    body.inert=tools.inert=check.disabled=tree.disabled=true;
    try{await fn();return true}catch(e){
      if(!data)project.textContent='暂时无法定位，请重新检查';
      if(e.checkLog)recheck=true;
      say(e.message||String(e),true);return false;
    }
    finally{
      busy=false;page.removeAttribute('aria-busy');
      body.inert=tools.inert=check.disabled=tree.disabled=false;
      if(!resumeForm()&&target&&active&&!page.contains(document.activeElement))
        (body.querySelector('[aria-current=true]')||check).focus({preventScroll:true});
    }
  }
  async function chooseTree(){
    const listing=await call('activity',{request:{action:'projects'}});
    showTrees(listing.paths);
    body.replaceChildren();tools.replaceChildren();say();
    project.textContent=paths.length?'请先选择工作树':'还没有可用的工作树';
    scope.textContent=scope.title=listing.unavailable?'有 '+listing.unavailable+' 个工作树暂时无法核对。':'尚未选择工作目录';
    const box=card(body,paths.length?'选择工作目录':'先连接 Git 历史');
    if(!paths.length){
      message(box,'在项目库打开一个 Git 项目，选择「Git 历史」并核对连接。普通文件夹仍可在画布中查看。');
      if(target.library)go2('打开项目库',target.library,row(box));
      return
    }
    message(box,tab==='options'?'选中后可以查看存档权限。选择目录不会切换分支或更改权限。':'选中后查看该工作树的任务和存档。选择目录不会切换分支。');
    const search=h('input','ac-pick-search',null,box);
    search.type='search';search.value='';search.placeholder='搜索目录名或路径';search.setAttribute('aria-label',search.placeholder);
    const out=h('div','ac-pick-results',null,box);
    function draw(){
      out.replaceChildren();
      const term=search.value.trim().toLocaleLowerCase();
      const found=paths.filter(p=>p.toLocaleLowerCase().includes(term));
      if(!found.length)message(out,'没有匹配的工作树。');
      for(const dir of found.slice(0,12)){
        const option=h('button','ac-pick',null,out);option.type='button';option.title=dir;
        h('strong','',treeTitles.get(dir),option);h('span','ac-note',dir,option);
        option.onclick=()=>switchTree(dir)
      }
      if(found.length>12)message(out,'共 '+found.length+' 个结果，可继续输入或使用上方工作树列表。')
    }
    search.oninput=draw;draw()
  }
  async function read(action='status') {
    if(target&&globalThis.canvasPortable&&path==null&&selected==null&&!decisionId)return chooseTree();
    await checkTarget();
    const result=await activityRequest(path,action);
    if(!target&&repo?.path!==path)throw Error('当前项目已切换，请重新打开任务页。');
    if(target&&selected!=null&&!result.tasks.some(t=>t.id===selected)){
      data=null;tools.replaceChildren();body.replaceChildren();
      throw Error('指定任务不在此工作树中，请核对任务编号和项目位置。');
    }
    if(decisionId&&!result.decisions?.some(n=>n.id===decisionId)){
      data=null;tools.replaceChildren();body.replaceChildren();
      throw Error('原决定已不在当前工作树的可见记录中，请重新核对。');
    }
    data=result;recheck=false;
    render();
    if(action==='refresh')notifyChange();
  }
  function notifyChange(){
    const updated=target?.onUpdated;
    if(updated)Promise.resolve().then(updated).catch(()=>{ /* 不把徽标刷新失败当作写入失败。 */ });
  }
  function submit(action,params,success) {
    return run(async()=>{
      await checkTarget();
      const result=await activityRequest(path,action,params);
      changed=false;
      if(result.task)selected=result.task;
      if(action==='decision')decisionId=null;
      if(action==='start')query='';
      if(!['mode','pause','decision'].includes(action))tab='tasks';
      const receipt=success(result);
      data=null;tools.replaceChildren();body.replaceChildren();
      try{await read();say(receipt)}
      catch(e){say(receipt+'　已执行，刷新失败。请重新检查。'+e,true)}
      notifyChange();
    });
  }
  function changeTab(next) {
    if(!mayChange())return;
    tab=next;say();
    decisionId=null;
    // 拦截后保留输入，用户返回任务或查看记录时再读取本次拦截依据。
    if(recheck)return run(()=>read());
    render();
  }
  function render(){
    changed=false;tools.replaceChildren();body.replaceChildren();
    project.title=path;
    project.textContent=data.branch+'  ·  '+short(data.head)+'  ·  '+time(data.checked)+' 本地检查';
    scope.textContent='当前目录　'+path;scope.title=path;
    const count=data.alerts?.length || 0;
    for(const [id,text] of [['tasks','任务 '+data.tasks.length],['changes','改动 '+data.dirty.length],
        ['alerts','保护提醒 '+count],['decisions','项目决定'],['events','本地记录'],['options',taskMode(data)]]){
      const control=go2(text,()=>changeTab(id),tools,id==='options'?'ac-mode':'ac-tab');
      control.setAttribute('aria-pressed',String(tab===id));
      if(id==='alerts'&&count)control.dataset.warn='true';
      if(id==='options'){
        control.title='存档模式与暂停设置';
        control.setAttribute('aria-label','存档设置 · '+text);
      }
    }
    if(tab==='tasks')tasks();
    if(tab==='changes')changes();
    if(tab==='alerts')alerts();
    if(tab==='decisions')decisions();
    if(tab==='events')events();
    if(tab==='options')options();
    body.scrollTop=0;
    if(tab==='decisions'&&decisionId)body.querySelector('.ac-decision-focus')?.scrollIntoView({block:'nearest'});
  }

  function tasks() {
    const wrap=h('div','ac-columns',null,body);
    const side=h('div','ac-list',null,wrap);
    const add=go2('＋ 登记任务',start,side,'go');
    add.id='acAdd';
    if(data.mode==='C'&&!data.paused&&data.head)go2('开独立工作树',fork,side);
    const ordered=[...data.tasks].sort((a,b)=>b.updated-a.updated);
    if(!ordered.length) {
      message(side,'此工作树尚未登记任务。');
      const welcome=card(wrap,'从一项任务开始');
      message(welcome,'当前只显示所选工作树的任务。可以在右上角切换工作树。');
      for(const [j,text] of ['登记任务，写清准备修改的文件。','在所选目录中修改并保存文件。','完成任务后，核对改动并存档。'].entries()){
        const item=h('div','ac-step',null,welcome);
        h('span','',j+1,item);h('div','',text,item);
      }
      if(data.paused)message(welcome,'已暂停任务提交和开线。若要恢复，请查看上方的存档设置。');
      else if(data.mode!=='C')message(welcome,'默认只给建议。点击上方「只读建议」可查看当前仓库的存档权限。');
      go2(folderLabel,openFolder,row(welcome));return;
    }
    const entries=[],detail=card(wrap);
    let shown;
    function focusTask(task){
      if(shown&&task===shown)return;
      shown=task;
      for(const {button,item} of entries)button.setAttribute('aria-current',String(item===task));
      detail.replaceChildren();detail.scrollTop=0;
      if(!task){message(detail,'没有匹配的任务。试试其他关键词。');return}
      selected=task.id;
      showTask(detail,task);
    }
    function filter(){
      const value=query.trim().toLocaleLowerCase();
      let first,current;
      for(const {button,key,item} of entries){
        button.hidden=value!==''&&!key.includes(value);
        if(!button.hidden){first??=item;if(item.id===selected)current=item}
      }
      focusTask(current||first);
    }
    if(ordered.length>6){
      const search=h('input','ac-search',null,side);
      search.type='search';search.placeholder='搜索任务、编号或执行者';
      search.setAttribute('aria-label','在当前工作树中搜索任务');
      search.value=query;
      search.oninput=()=>{query=search.value;filter()};
    }else query='';
    for(const t of ordered){
      const b=h('button','ac-task',null,side);
      b.type='button';
      entries.push({button:b,item:t,key:[t.title,t.ai,t.id,t.commit].join(' ').toLocaleLowerCase()});
      h('strong','',t.title,b);
      const brief=h('span','ac-note',t.ai+' · '+taskState(t)+' · '+archiveState(t),b);
      if(t.archive==='blocked'||t.archive==='partial')brief.dataset.warn='true';
      b.onclick=()=>{say();focusTask(t)};
    }
    filter();
    side.querySelector('[aria-current=true]')?.scrollIntoView({block:'nearest'});
  }
  function showTask(box,t) {
    const header=h('div','ac-title',null,box);
    h('h3','',t.title,header);h('span','trial-tag',t.ai,header);
    if(t.created||t.updated)message(box,time(t.created)+' 登记　·　'+time(t.updated)+' 更新');
    const stats=h('div','ac-stats',null,box);
    for(const [key,value,risk] of [
      ['工作',taskState(t),t.state==='error'],['存档',archiveState(t),['blocked','partial'].includes(t.archive)],
      ['保护',protectionState(t),t.protection==='partial'],['验收',acceptanceState(t),t.acceptance==='rejected']]){
      const column=h('div','',null,stats);
      h('span','ac-note',key,column);
      const item=h('strong','',value,column);
      if(risk)item.dataset.warn='true';
      if(key==='保护')item.title='仅表示本地 Git 覆盖情况，独立副本和实际恢复需另行验证。';
    }
    if(Number.isInteger(t.progress)&&t.progress>=0&&t.progress<=100){
      const progress=h('div','ac-progress',null,box);
      h('span','ac-note','本地进度',progress);
      const bar=h('progress','',null,progress);
      bar.setAttribute('aria-label','本地进度');bar.max=100;bar.value=t.progress;
      h('span','',t.progress+'%',progress);
    }
    if(t.issue){
      const blocked=h('div','ac-blocked',null,box);
      h('strong','',t.issue.reason||'上次操作未完成',blocked);trace(blocked,t.issue);
    }
    const meta=h('details','ac-meta',null,box);
    h('summary','',t.commit?'版本与编号 · '+short(t.commit):'任务编号与起点',meta);
    label(meta,'任务编号',t.id);
    label(meta,'起点版本',t.base||'无存档');
    if(t.commit)label(meta,'成果存档',t.commit);
    else if(t.files.length)label(box,'登记范围',t.files.join('、'));
    h('div','ac-hint',taskHint(t,data),box);
    if(t.commit) {
      if(t.saved?.length){label(box,'本次已存',t.saved.join('、'))}
      if(t.remaining?.length)fileList(box,t.remaining);
      const actions=row(box);
      if(target){
        const locate=target.locate;
        if(locate)go2('定位到画布',()=>{
          // 由工作区先记住当前工作树和焦点，然后再离开任务页。
          if(mayChange())locate(t.commit,path);
        },actions);
      }else go2('定位到画布',async()=>{
        const hash=t.commit;
        let node;
        const ok=await run(async()=>{
          await checkTarget();
          await reload(path);
          await checkTarget();
          node=G.by.get(hash);
          if(!node)throw Error('当前画布还没有这次存档。');
        });
        if(ok&&node&&leave()){pick(node);go(node)}
      },actions);
      go2('记录验收',()=>recordDecision(t),actions,'go');
      return;
    }
    if(t.state==='run'||t.state==='ask') {
      const ops=row(box);
      go2(folderLabel,openFolder,ops);
      go2('中断',()=>finish(t,'stop'),ops);
      go2('完成任务',()=>finish(t,'done'),ops,'go');
    }else if(t.state==='done'&&!data.paused&&data.dirty.length&&t.base===data.head&&t.branch===data.branch){
      go2('预览存档',()=>preview(t),row(box),'go');
    }
  }
  function form(title,text) {
    changed=false;body.replaceChildren();body.scrollTop=0;say();
    const f=h('form','ac-card ac-form',null,body);
    f.autocomplete='off';
    const remember=e=>{
      if(!e?.target?.matches?.('input,textarea,select'))return;
      f.lastField=e.target;
      if(note.className==='ac-draft')say()
    };
    f.addEventListener?.('focusin',remember);
    f.oninput=f.onchange=e=>{changed=true;remember(e)};
    h('h3','',title,f);message(f,text);
    return f;
  }
  function buttons(f,text,accept) {
    const actions=row(f);
    go2('返回',()=>changeTab(tab),actions);
    const confirm=h('button','btn go',text,actions);
    confirm.type='submit';
    f.onsubmit=e=>{e.preventDefault();if(!busy)accept()};
    const initial=f.querySelector('input,textarea');
    if(initial){initial.dataset.focus='';if(!busy)initial.focus()}
  }
  function start() {
    const f=form('登记新任务','登记前已有的修改不会自动归入新任务。登记或结束任务只更新本地记录。');
    const name=field(f,'任务名称');name.required=true;name.maxLength=100;name.pattern='.*\\S.*';name.placeholder='例如：补充使用说明';
    const ai=agentField(f);
    const files=field(f,'预计修改的文件（可选，每行一条相对路径）','textarea');
    files.rows=2;files.placeholder='说明.md';
    message(f,'未指定范围的任务，结束后需要手动勾选文件并确认。');
    buttons(f,'开始任务',()=>submit('start',{ai:ai.value,title:name.value.trim(),files:taskFiles(files.value)},()=> '已登记，可以开始修改当前工作目录中的文件。'));
  }
  function finish(t,state) {
    const done=state==='done';
    const f=form(done?'完成这项任务？':'中断这项任务？',done?'请确认文件已经保存。完成后仍需单独核对存档。':'保留现有文件和未存改动，不会提交。');
    label(f,'任务',t.title);label(f,'执行者',t.ai);
    let link;
    if(done&&t.files.length&&data.head&&data.head!==t.base&&data.branch===t.branch){
      const item=h('label','ac-link',null,f);
      link=h('input','',null,item);link.type='checkbox';
      h('span','','核对并关联现有存档 '+short(data.head)+'。仅在这次改动已由执行者存好时勾选。',item);
    }
    buttons(f,done?'确认完成':'确认中断',()=>submit('finish',
      {task:t.id,round:t.round,state,...(link?.checked?{commit:data.head}:{})},
      r=>r.commit?'已关联存档 '+short(r.commit):done?'已记录完成。':'已记录中断，现场已保留。'));
  }
  function preview(t) {
    const f=form('预览存档','检查本任务可纳入的文件。其他任务或原本就有的修改应保留原样。');
    const msg=field(f,'中文存档说明');msg.maxLength=100;msg.required=true;msg.value=t.title;
    message(f,'勾选本任务的文件。登记前已有的修改不能纳入。');
    const picker=h('div','ac-picker',null,f);
    const candidates=data.dirty.map(path=>{
      const item=h('label','',null,picker),input=h('input','',null,item);
      input.type='checkbox';input.checked=t.files.includes(path);
      h('span','',path,item);
      return {path,input};
    });
    buttons(f,'核对清单',()=>run(async()=>{
      await checkTarget();
      const files=candidates.filter(c=>c.input.checked).map(c=>c.path);
      if(!files.length)throw Error('请先勾选本任务的文件。');
      const plan=await activityRequest(path,'preview',{task:t.id,message:msg.value.trim(),files});
      const box=cardAfterPreview(plan);
      const actions=row(box);
      go2('返回',()=>changeTab('tasks'),actions);
      if(data.mode==='C'&&!data.paused&&plan.ticket&&plan.files.length)
        go2('确认存档',()=>submit('save',{ticket:plan.ticket},r=>'已存档 '+short(r.commit)),actions,'go');
      else if(data.mode!=='C')go2('查看存档设置',()=>changeTab('options'),actions);
    }));
  }
  function cardAfterPreview(plan) {
    changed=false;body.replaceChildren();body.scrollTop=0;
    const box=card(body,data.mode==='C'?'确认本次存档':'存档建议');
    label(box,'目标',plan.branch+' · '+short(plan.head));
    label(box,'说明',plan.message);
    if(plan.files.length)fileList(box,plan.files);else message(box,'没有可纳入的文件。');
    message(box,data.mode==='C'?'本任务只存一次，仅提交上面列出的文件。清单外的改动仍需单独处理。':'当前仅提供建议。要由画布执行，请先切换模式，再重新预览。');
    return box;
  }
  function fork() {
    const f=form('开独立工作树','从当前已存档的版本开一条新支线。原工作目录和未存改动保留原样。');
    label(f,'起点',data.branch+' · '+short(data.head));
    const ai=agentField(f),name=field(f,'方案名称');
    name.required=true;name.maxLength=60;name.pattern='.*\\S.*';name.placeholder='例如：高对比界面';
    const hint=message(f,'');
    const branch=()=> '试-'+({'Claude Code':'Claude','DeepSeek Harness':'DSH'}[ai.value]||ai.value)+'-'+name.value.trim();
    ai.onchange=name.oninput=()=>{hint.textContent='新支线 · '+branch()};ai.onchange();
    buttons(f,'创建独立工作树',()=>submit('fork',{name:branch(),from:data.head},r=>'已创建 '+r.branch+' · '+r.path));
  }
  function changes(){
    const box=card(body,'当前未存改动');
    message(box,'这里显示整个工作目录的变化。任务的可存档范围需要单独核对。');
    if(data.dirty.length)fileList(box,data.dirty);
    else message(box,'没有可见的未存改动。');
    if(data.skipped)h('p','alert',data.skipped+' 项被排除或仅记录文件信息，请另行核对。',box);
    go2(folderLabel,openFolder,row(box));
  }
  function trace(parent,entry){
    if(!entry.code&&!entry.requestId&&!entry.action)return;
    const meta=h('div','ac-trace',null,parent);
    if(entry.action)h('span','',actionNames[entry.action]||entry.action,meta);
    if(entry.code)h('code','',entry.code,meta);
    if(entry.requestId)h('span','','请求编号 '+entry.requestId,meta);
  }
  function taskLink(parent,id,worktree){
    if(!id)return;
    const t=data.tasks.find(t=>t.id===id);
    if(t)go2('看任务',()=>{query='';selected=t.id;changeTab('tasks')},parent);
    else if(worktree&&target){
      const dir=paths.find(p=>leaf(p)===worktree||p===worktree);
      if(dir&&dir!==path)go2('看任务',()=>switchTree(dir,id),parent);
    }
  }
  function alerts(){
    const box=card(body,'保护提醒');
    message(box,'当前目录中值得核对的改动。本地 Git 只保护已存入的内容，独立副本需另行验证。');
    if(!data.alerts?.length)message(box,'本次没有需单独提醒的文件。');
    for(const alert of data.alerts||[]){
      const line=h('div','ac-entry',null,box);
      const info=h('div','',null,line);
      h('strong','',alert.path||'需核对的任务',info);
      message(info,alert.reason);trace(info,alert);
      taskLink(line,alert.task);
    }
    const actions=row(box);
    go2('查看全部改动',()=>changeTab('changes'),actions);
    go2(folderLabel,openFolder,actions);
  }
  function recordDecision(t,advice){
    const f=form(t?'记录验收':'记录项目决定',t?
      '结论仅针对下方已存版本。不能据此认定未存部分通过验收，也不会发布或合并。':
      '只在项目内留一条记录。继续方向或重启意向不会切换支线、合并或解除暂停。');
    if(t){
      label(f,'任务',t.title);label(f,'验收版本',t.commit);
      if(t.remaining?.length)h('p','alert','有 '+t.remaining.length+' 项当时未保存，不在本次验收范围内。',f);
    }
    const kind=field(f,t?'验收结论':'决定类型','select');
    h('option','',t?'请选择结论':'请选择决定类型',kind).value='';
    for(const key of (t?['accept','reject']:['continue','alternative','hold','resume','note'])){
      h('option','',decisionNames[key],kind).value=key;
    }
    kind.required=true;kind.value='';
    const subject=t?null:field(f,'适用支线或方案名');
    if(subject){subject.value=advice?.scope||data.branch;subject.maxLength=160;subject.required=true}
    const note=field(f,'简短说明');
    note.required=true;note.maxLength=160;
    note.placeholder=t?'例如：核对了本次存档中的分类说明':'例如：沿标签分类继续，保留颜色方案';
    buttons(f,t?'确认记录验收':'保存决定',()=>{
      if(!kind.value)return say(t?'请选择验收结论。':'请选择决定类型。',true);
      if(!note.value.trim()||(subject&&!subject.value.trim()))return say('请补充适用范围和简短说明。',true);
      submit('decision',{kind:kind.value,scope:t?t.branch:subject.value.trim(),note:note.value.trim(),...(t?{task:t.id,revision:t.commit}:{})},
        ()=>t?'验收结论已记录，Git 未改动。':'已记录决定，原有支线及暂停状态保持不变。');
    });
  }
  function decisions(){
    const box=card(body);
    const top=h('div','ac-title',null,box);
    h('h3','','项目决定',top);go2('记录项目决定',()=>recordDecision(),top,'go');
    message(box,'显示当前工作树最近 100 条记录和仍待确认的建议。验收请在对应的已存档任务中记录。');
    if(!data.decisions?.length)message(box,'暂无决定。可以记录继续方向、备选方案或搁置理由。');
    for(const item of [...(data.decisions||[])].sort((a,b)=>b.time-a.time)){
      const entry=h('div','ac-entry',null,box);
      if(decisionId===item.id)entry.classList.add('ac-decision-focus');
      const info=h('div','',null,entry);
      const head=h('div','ac-line',null,info);
      const pending=item.source==='suggestion'&&item.kind!=='note'&&item.pending!==false;
      h('span',item.source==='user'?'trial-tag':'ac-advice',item.source==='user'?'用户记录':pending?'待确认建议':'工具记录',head);
      h('strong','',decisionNames[item.kind]||item.kind,head);
      h('span','ac-note',time(item.time),head);
      const subject=h('div','ac-subject',item.scope,info);
      if(item.revision)h('span','',' · '+short(item.revision),subject).title=item.revision;
      h('div','ac-detail',item.note,info);
      const links=row(entry);
      if(pending)go2('记录选择',()=>recordDecision(null,item),links);
      taskLink(links,item.task,item.worktree);
    }
  }
  function reconcile(){
    return run(async()=>{
      await checkTarget();
      const {items}=await activityRequest(path,'reconcile');
      body.replaceChildren();body.scrollTop=0;
      const box=card(body);
      const top=h('div','ac-title',null,box);
      h('h3','','核对请求结果',top);go2('返回本地记录',()=>changeTab('events'),top);
      message(box,'核对中断和失败的请求，不会重试写入。结果未确认时，请先查看 Git 历史。');
      if(!items?.length)message(box,'暂无需要核对的请求。');
      for(const item of items||[]){
        const line=h('div','ac-entry',null,box);
        const info=h('div','',null,line);
        const state=h('strong','',({verified:'已核实',failed:'未完成',unknown:'结果待核实'}[item.state]||'结果待核实'),info);
        if(item.state!=='verified')state.dataset.warn='true';
        message(info,item.reason);
        if(item.commit)label(info,'对应存档',item.commit);
        trace(info,item);taskLink(line,item.task);
      }
    });
  }
  function events(){
    const box=card(body);
    const top=h('div','ac-title',null,box);
    h('h3','','最近的本地记录',top);
    go2('核对请求结果',reconcile,top);
    if(!data.events.length)message(box,'暂无本地记录。');
    for(const e of [...data.events].sort((a,b)=>b.id-a.id)){
      const line=h('div','ac-event',null,box);
      h('span','ac-note',time(e.time),line);
      const detail=h('div','ac-detail',null,line);
      const text=h('span','',e.summary,detail);
      if(e.kind==='blocked')text.dataset.warn='true';
      if(e.reason&&!e.summary?.includes(e.reason))message(detail,e.reason);
      trace(detail,e);taskLink(line,e.task);
    }
  }
  function options(){
    const box=card(body,'存档设置');
    const managed=data.mode==='C';
    label(box,'当前目录',path);
    label(box,'存档模式',managed?'C · 画布统一执行':'B · 只读建议');
    message(box,'设置适用于当前仓库的已连接工作树。B 模式由执行者自行存档。C 模式允许任务入口和本机接口按规则提交或开线。');
    message(box,'暂停只拦截任务提交和开线，仍可登记任务、记录进度。此设置不创建云端计划。');
    const controls=row(box);
    go2(data.paused?'恢复任务写入':'暂停任务写入',()=>submit('pause',{paused:!data.paused},()=>data.paused?'已恢复。':'已暂停。'),controls);
    go2(managed?'切回只读建议':'启用统一执行',()=>{
      const f=form(managed?'切回只读建议？':'允许当前仓库按任务写入？',managed?'关闭任务提交与独立开线入口。':'开启后，本地工具也能按规则请求写入。不会自动合并或推送。');
      label(f,'目录',path);
      buttons(f,managed?'确认关闭':'确认开启',()=>submit('mode',{mode:managed?'B':'C'},()=>managed?'已切回只读建议。':'已启用统一执行。'));
    },controls,'go');
  }
  function show(source) {
    if(working||busy||document.querySelector('dialog[open]'))return false;
    if(active&&!leave())return false;
    if(!source&&(!repo||repo.demo))return false;
    active=true;changed=false;target=source;returnFocus=document.activeElement;
    path=target?target.path:repo.path;data=null;selected=target?.taskId??null;
    tab=selected==null&&tabs.includes(target?.tab)?target.tab:'tasks';
    decisionId=tab==='decisions'?target?.decisionId||null:null;
    query=typeof target?.query==='string'?target.query:'';recheck=false;page.hidden=false;
    selector.hidden=!target;
    showTrees([]);loading();
    return run(()=>read());
  }
  close.onclick=back;
  check.onclick=()=>{if(mayChange())return run(()=>read('refresh'))};
  for(const id of ['bActivity','bActivitySlim']){
    const button=$(id);
    if(button)button.onclick=()=>{
      if(typeof dispatchEvent==='function')return dispatchEvent(new CustomEvent('canvas-open-tasks',{detail:{path:repo?.demo?null:repo?.path}}));
      return show(null);
    };
  }
  return {
    open:(path,taskId,options)=>show({...options,path,taskId}),
    snapshot:()=>active?{tree:path,taskId:tab==='tasks'?selected:null,tab,...(query?{query}:{}),...(decisionId?{decisionId}:{})}:{},
    leave,path:()=>active?path:null,busy:()=>busy,hasDraft:()=>active&&changed
  };
})();
