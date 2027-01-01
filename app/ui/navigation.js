'use strict';
// 唯一导航栏。折叠面板只控制入口，不改变工作树、选择或存档。
function createWorkspaceNav({nav,page,ico,btn,ib,box,select,go,chooseMode,goBack,search,projectActions,chooseWorktree}){
  const header=$('projectHead'),chrome=$('lcWin'),route=$('lcRoute');
  const views=['route','gallery','git'];
  const labels={canvas:'画布',library:'项目库',tasks:'任务与存档',pending:'待确认',lab:'试验区',dot:'Dot 管理中心',
    timeline:'时间线',handoff:'交接与统计',scan:'发现与整理',review:'目录关联',insights:'整理线索',shared:'共享素材',log:'整理记录',hidden:'已忽略项目',
    protect:'备份与恢复',settings:'设置'};
  const read=(k,v)=>{try{return JSON.parse(localStorage.getItem('nav.'+k))??v}catch{return v}};
  const save=(k,v)=>{try{localStorage.setItem('nav.'+k,JSON.stringify(v))}catch{}};
  const controls=new Map(),groups=new Map();
  let current=null,groupKey='',signature='',projects=[],activeTab='',display=null,openPopup=null;
  const icon=(parent,name)=>ico(parent,name);
  const scroll=box(nav,'vs-scroll');
  const primary=box(scroll,'vs-primary');
  const indicator=box(primary,'vs-active');
  indicator.setAttribute('aria-hidden','true');
  function entry(parent,id,key,group){
    const b=btn(parent,labels[id],()=>go(id),key,'lc-navbtn vs-link');
    b.dataset.place=id;controls.set(id,b);
    if(group)b.dataset.group=group;
    return b
  }
  entry(primary,'canvas','canvas');entry(primary,'library','library');
  const tasks=entry(primary,'tasks','tasks');tasks.title='任务与存档 · Ctrl+J';
  const pending=entry(primary,'pending','check');
  function group(id,title,initial){
    const section=box(scroll,'vs-group');
    const trigger=btn(section,title,null,null,'vs-group-title');
    icon(trigger,'down');
    const wrap=box(section,'vs-collapse'),body=box(wrap,'vs-items');
    wrap.id='nav-'+id;trigger.setAttribute('aria-controls',wrap.id);
    function isOpen(){return trigger.getAttribute('aria-expanded')==='true'}
    function expand(value,remember=true){
      trigger.setAttribute('aria-expanded',String(value));wrap.inert=!value;
      wrap.setAttribute('aria-hidden',String(!value));section.classList.toggle('vs-expanded',value);
      if(remember)save(id,value)
    }
    trigger.onclick=()=>expand(!isOpen());expand(read(id,initial),false);
    const info={body,trigger,section,expand,isOpen};
    groups.set(id,info);return info
  }
  const fav=group('common','常用项目',true);
  const manage=group('organize','项目整理',false);
  for(const [id,key] of [['scan','scan'],['insights','check'],['lab','flask'],['shared','share'],['hidden','hidden'],['log','paper']])entry(manage.body,id,key,'organize');
  const flow=group('flow','管家与记录',false);
  for(const [id,key] of [['dot','dot'],['timeline','clock'],['handoff','handoff'],['protect','shield']])entry(flow.body,id,key,'flow');
  const foot=box(nav,'vs-footer');
  const openSettings=entry(foot,'settings','gear');
  openSettings.setAttribute('aria-haspopup','dialog');openSettings.setAttribute('aria-controls','preferences');
  h('kbd','','Ctrl ,',openSettings);
  const left=box(page.querySelector('.lc-top'),'vs-chrome');
  route.before(left);
  const collapse=ib(left,'切换侧栏 · Ctrl+B','panel',()=>toggle());
  const prev=ib(left,'返回上一页','back',goBack);
  const actions=box(page.querySelector('.lc-top'),'ws-top');actions.id='wsTop';
  chrome.before(actions);
  const add=btn(actions,'添加项目',()=>go('scan'),'plus','vs-add');
  const worktree=btn(actions,'工作树',()=>chooseWorktree(current),'folder','vs-tree');worktree.hidden=true;
  ico(worktree,'down');
  const switcher=box(header,'vs-project');
  const projBtn=btn(switcher,'',null,null,'vs-name');
  const name=h('span','',null,projBtn);
  ico(projBtn,'down');
  const listbox=box(switcher,'vs-popup vs-project-menu');listbox.hidden=true;
  listbox.setAttribute('role','group');listbox.setAttribute('aria-label','切换画布项目');
  const entryField=h('input','',null,listbox);entryField.type='search';entryField.placeholder='搜索项目';entryField.setAttribute('aria-label','筛选画布项目');
  const list=box(listbox,'vs-proj-list');
  list.id='vsProjectOptions';list.setAttribute('role','listbox');list.setAttribute('aria-label','画布项目');
  entryField.setAttribute('role','combobox');entryField.setAttribute('aria-controls',list.id);
  entryField.setAttribute('aria-expanded','true');entryField.setAttribute('aria-autocomplete','list');
  let pointed=null;
  function point(b){
    pointed?.setAttribute('aria-selected','false');
    pointed=b;
    if(!b){entryField.removeAttribute('aria-activedescendant');return}
    entryField.setAttribute('aria-activedescendant',b.id);b.setAttribute('aria-selected','true');
    b.scrollIntoView({block:'nearest'})
  }
  function hide(){
    if(openPopup){
      openPopup.popup.hidden=true;
      openPopup.button.setAttribute('aria-expanded','false');
      openPopup=null
    }
  }
  function menuButton(button,popup,onOpen){
    button.setAttribute('aria-expanded','false');
    button.onclick=()=>{
      const was=openPopup?.button===button;hide();
      if(was)return;
      openPopup={button,popup};button.setAttribute('aria-expanded','true');
      popup.hidden=false;onOpen()
    }
  }
  function projectList(){
    list.replaceChildren();
    const q=entryField.value.trim().toLowerCase();
    const names=new Map();
    for(const p of projects)names.set(p.name,(names.get(p.name)||0)+1);
    const rows=projects.filter(p=>(q||!p.foldedInto||p.id===current?.id)&&[p.name,p.kind,...p.locations].join(' ').toLowerCase().includes(q));
    for(const [i,p] of rows.entries()){
      const b=btn(list,p.name,()=>{
        hide();projBtn.focus({preventScroll:true});
        if(p.id!==current?.id)select(p.id)
      },libraryFileType(p.kind,p.git),'vs-pick');
      b.id='vsProjectOption'+i;b.tabIndex=-1;b.setAttribute('role','option');b.setAttribute('aria-selected','false');
      b.setAttribute('aria-current',String(p.id===current?.id));
      const duplicate=names.get(p.name)>1;
      const hint=duplicate?p.locations[0]:p.kind;
      h('small',duplicate?'vs-place':'',hint,b);
      b.title=p.locations.join('、');
    }
    if(!rows.length)h('p','vs-hint','没有匹配的项目',list).setAttribute('role','status');
    point((!q&&list.querySelector('[aria-current=true]'))||list.querySelector('button'))
  }
  menuButton(projBtn,listbox,()=>{entryField.value='';projectList();entryField.focus()});
  entryField.oninput=e=>{if(!e.isComposing)projectList()};
  entryField.addEventListener('compositionend',projectList);
  const modes=box(header,'vs-modes');
  modes.setAttribute('role','group');modes.setAttribute('aria-label','画布视图');
  const pointer=box(modes,'vs-pointer');pointer.setAttribute('aria-hidden','true');
  const tabs=views.map((id,i)=>{
    const b=btn(modes,['发展路线','成果版本','Git 历史'][i],()=>{if(activeTab!==id)chooseMode(id)},['route','grid','tree'][i],'vs-tab');
    b.dataset.mode=id;return b
  });
  const context=box(header,'vs-project-actions');
  const find=ib(context,'搜索版本 · Ctrl+F','search',search);
  const more=ib(context,'项目操作','more',()=>{});
  const pop=box(context,'vs-popup vs-actions');pop.hidden=true;
  for(const [id,label,key] of [['archive','项目档案','paper'],['task','任务记录','tasks'],['handoff','交接与统计','handoff'],['protect','备份与恢复','shield'],['edit','整理项目信息','gear']]){
    btn(pop,label,()=>{hide();projectActions(id,current)},key,'vs-action')
  }
  menuButton(more,pop,()=>pop.querySelector('button').focus());
  document.addEventListener('pointerdown',e=>{if(openPopup&&!openPopup.button.parentElement.contains(e.target))hide()},true);
  document.addEventListener('focusin',e=>{
    if(openPopup&&e.target!==openPopup.button&&!openPopup.popup.contains(e.target))hide()
  });
  // 在画布快捷键之前处理，避免 Escape 穿过弹层关掉后面的详情。
  function keys(e){
    if(!openPopup||e.isComposing||e.keyCode===229)return false;
    const {popup,button}=openPopup;
    if(e.key==='Escape'){hide();button.focus({preventScroll:true})}
    else if(popup===listbox&&e.ctrlKey&&!e.altKey&&e.key.toLowerCase()==='f'){
      entryField.focus();entryField.select()
    }else if(e.ctrlKey||e.metaKey||e.altKey)return false;
    else if(popup===listbox&&e.key==='Enter')pointed?.click();
    else if(e.key==='ArrowUp'||e.key==='ArrowDown'){
      const options=Array.from(popup.querySelectorAll('button:not(:disabled)'));
      if(options.length){
        const index=options.indexOf(popup===listbox?pointed:document.activeElement);
        const next=options[(index+(e.key==='ArrowDown'?1:-1)+options.length)%options.length];
        if(popup===listbox)point(next);else next.focus()
      }
    }else return false;
    e.preventDefault();e.stopImmediatePropagation();return true
  }
  function toggle(force){
    const slim=force===undefined?!page.classList.contains('lc-slim'):force;
    page.classList.toggle('lc-slim',slim);collapse.setAttribute('aria-pressed',String(!slim));save('slim',slim);
    if(!slim&&display)highlight(display);
  }
  toggle(read('slim',false));
  function highlight(id){
    display=id;
    const target=controls.get(id);
    for(const [key,button] of controls)button.setAttribute('aria-current',String(key===id));
    const activeSection=target?.dataset.group;
    if(activeSection&&activeSection!==groupKey)groups.get(activeSection)?.expand(true,false);
    groupKey=activeSection;
    const main=target?.parentElement===primary;
    primary.classList.toggle('vs-selected',main);
    if(main&&!page.classList.contains('lc-slim')){
      indicator.style.transform='translateY('+target.offsetTop+'px)';
      indicator.style.height=target.offsetHeight+'px'
    }
    for(const b of fav.body.children)b.setAttribute('aria-current',String(id==='canvas'&&b.dataset.project===current?.id))
  }
  function draw({id,project,tree,view,common,all,count,canBack,showCommon}){
    hide();current=project;projects=all;
    const stamp=JSON.stringify(common.map(p=>[p.id,p.name,p.kind,p.git]));
    fav.section.hidden=!showCommon||!common.length;
    if(signature!==stamp){
      signature=stamp;fav.body.replaceChildren();
      for(const p of common){
        const b=btn(fav.body,p.name,()=>select(p.id),libraryFileType(p.kind,p.git),'lc-navbtn vs-project-link');
        b.dataset.project=p.id;b.title=p.name+' · '+p.locations.join('、')
      }
    }
    const badge=pending.querySelector('small');
    if(count){(badge||h('small','',null,pending)).textContent=String(count)}else badge?.remove();
    prev.disabled=!canBack;
    add.hidden=!['library','lab'].includes(id);
    worktree.hidden=!chooseWorktree||id!=='canvas'||view!=='route'||!(project?.gitPaths?.length>1||project?.gitPaths?.length&&!tree);
    if(!worktree.hidden){
      const parts=tree?.split(/[\\/]/)||[];
      const duplicate=tree&&project.gitPaths.some(p=>p!==tree&&p.split(/[\\/]/).at(-1)===parts.at(-1));
      const title=tree?parts.slice(duplicate?-2:-1).join(' / '):'选择工作树';
      worktree.querySelector('span').textContent=title;
      worktree.setAttribute('aria-label','查看工作树 · '+title);
      worktree.title=tree||'请核对查看位置'
    }
    header.hidden=id!=='canvas'||!project;header.inert=header.hidden;
    if(id==='canvas'&&project){
      const git=project.id==='canvas'||!!(globalThis.canvasPortable&&project.git);
      name.textContent=project.name;projBtn.title=project.name+' · 切换项目';
      activeTab=view;tabs[2].hidden=!git;
      modes.style.setProperty('--steps',git?'3':'2');
      pointer.style.transform='translateX('+(100*views.indexOf(view))+'%)';
      for(const tab of tabs)tab.setAttribute('aria-pressed',String(tab.dataset.mode===view));
      find.hidden=view==='git';
      route.textContent=labels.canvas+'    /    '+project.name
    }else route.textContent=labels[id]||'项目库';
    page.dataset.section=id;highlight(id)
  }
  window.addEventListener('resize',()=>{if(display)highlight(display)},{passive:true});
  return {draw,hide,keys,toggle,pending,highlight:()=>highlight(display)}
}
