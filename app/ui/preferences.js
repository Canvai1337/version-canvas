'use strict';
// 保持本机偏好与工作树权限、项目数据和云端计划彼此独立。
const canvasSettings=(()=>{
  const store='canvas:workspace:1';
  const choices={
    startup:['last','library','git'],accent:['clay','pine','iris','graphite'],
    density:['standard','compact'],motion:['full','system','reduce'],
    columns:[3,2,4,5,6],common:[true,false],map:[true,false],view:['grid','list'],
    muted:[false,true],speed:[1,.75,1.25,1.5,2],waveform:[true,false],blur:[false,true]
  };
  function sanitize(value){
    return Object.fromEntries(Object.entries(choices).map(([key,set])=>[key,set.includes(value?.[key])?value[key]:set[0]]))
  }
  if(typeof document==='undefined')return {sanitize};
  window.canvasVersionLabel=v=>v==='0.1.0'?'V0.1':'V'+v;
  const tabs={appearance:'外观',workspace:'项目与画布',media:'播放与批注',safety:'协作与保护',updates:'软件更新',keys:'快捷键',about:'关于'};
  const keywords={
    appearance:'强调色 颜色 陶橙 松绿 靛蓝 石墨 界面密度 紧凑 动画效果 减少动效 跟随系统 轻盈 标准 预览',
    workspace:'启动时打开 项目库视图 卡片 列表 每行卡片数 常用项目 侧栏 小地图 Git',
    media:'默认静音 音量 默认播放速度 视频音轨波形 切换窗口时暂停 声音',
    safety:'任务与存档 备份与恢复 权限 工作树 Dot 管理中心 已忽略项目 整理记录',
    updates:'检查更新 下载 安装 正式渠道 手动 自动 仅通知 GitHub',
    keys:'键盘 快捷操作 搜索 Ctrl Esc 方向键 F7',about:'版本号 版本画布 托盘 后台'
  };
  let search,clearSearch,nav,empty,previousFocus;

  const system=window.matchMedia('(prefers-reduced-motion: reduce)');
  let saved={},error=false,options,root,pane,info,reset,undo,active='appearance',controls;
  try{saved=JSON.parse(localStorage.getItem(store)||'{}')}catch{error=true}
  let value=sanitize(saved);
  const icons={
    appearance:'M12 3a9 9 0 1 0 0 18c2 0 2.5-1.5 1.5-3s0-3.5 2-3.5H18c2 0 3-1.5 3-3.5 0-4-4-8-9-8ZM7 12h.5M9 8h.5M14 7h.5M17 10h.5',
    workspace:'M3 5h8v6H3zM13 13h8v6h-8zM11 8h4q2 0 2 2v3M7 11v3q0 2 2 2h4',
    media:'M5 4h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2V6q0-2 2-2ZM10 8l6 4-6 4Z',
    safety:'M12 3 4 6v5q0 7 8 10 8-3 8-10V6ZM8.5 11.8l2.4 2.4 4.7-4.9',
    updates:'M4 10a8 8 0 0 1 14-4l2 2m0-5v5h-5M20 14a8 8 0 0 1-14 4l-2-2m0 5v-5h5',
    keys:'M4 5h16q2 0 2 2v10q0 2-2 2H4q-2 0-2-2V7q0-2 2-2ZM6 9h.4m3.5 0h.4m3.5 0h.4m3.5 0h.4M6 12h.4m3.5 0h.4m3.5 0h.4m3.5 0h.4M9 15h6',
    about:'M3 12a9 9 0 1 1 18 0 9 9 0 0 1-18 0ZM12 11v5M12 8h.1',
    search:'M3.5 10.5a7 7 0 1 1 14 0 7 7 0 0 1-14 0ZM16 16l5 5',
    close:'M6 6l12 12M18 6 6 18',
    brand:'M7 7.5v9M7 15c0-5 10-1 10-5.5M4.5 5a2.5 2.5 0 1 1 5 0 2.5 2.5 0 1 1-5 0M4.5 19a2.5 2.5 0 1 1 5 0 2.5 2.5 0 1 1-5 0M14.5 7a2.5 2.5 0 1 1 5 0 2.5 2.5 0 1 1-5 0',

    refresh:'M20 11a8 8 0 0 0-14-4L4 9m0-5v5h5M4 13a8 8 0 0 0 14 4l2-2m0 5v-5h-5',
    cog:'M9.5 4.8 10 2h4l.5 2.8 2 .9L19 4.3 21.7 8l-2.1 2 .3 2.4 2.1 1.7-1.7 4-2.8-.8-2 1.5L15 22H9l-.5-3.2-2-1.5-2.8.8-1.7-4 2.1-1.7.3-2.4-2.1-2L5 4.3l2.5 1.4ZM15.2 12a3.2 3.2 0 1 1-6.4 0 3.2 3.2 0 1 1 6.4 0',
    go:'m9 5 7 7-7 7',reset:'M4 11a8 8 0 1 1 2 7M4 5v6h6',
    tick:'M5 12l4 4L19 6',play:'M7 4v16l13-8Z',
    info:'M3 12a9 9 0 1 1 18 0 9 9 0 1 1-18 0ZM12 11v5M12 8v.3'
  };
  function apply(){
    const d=document.documentElement.dataset;
    d.accent=value.accent;d.density=value.density;
    d.motion=value.motion==='reduce'||value.motion==='system'&&system.matches?'reduce':'full';
    d.map=value.map?'show':'hide';
    for(const sync of controls||[])sync();
  }
  apply();
  system.addEventListener?.('change',apply);
  function update(change,fromReset=false){
    if(undo&&!fromReset){undo=null;reset.lastChild.nodeValue='恢复界面默认值'}
    const before=value;
    value=sanitize({...value,...change});
    apply();
    try{localStorage.setItem(store,JSON.stringify(value));error=false}catch{error=true}
    if(info)info.textContent=error?'未能保存，仅本次有效':'已保存到本机';
    options?.refresh?.(value,before);
  }
  function el(p,t,cls,text){
    const n=document.createElement(t);if(cls)n.className=cls;if(text)n.textContent=text;p.append(n);return n;
  }
  function icon(p,key){
    const ns='http://www.w3.org/2000/svg',svg=document.createElementNS(ns,'svg'),path=document.createElementNS(ns,'path');
    svg.setAttribute('viewBox','0 0 24 24');svg.setAttribute('aria-hidden','true');svg.classList.add('pref-icon');path.setAttribute('d',icons[key]);
    svg.append(path);p.prepend(svg);
  }
  function button(p,text,cls,fn){
    const b=el(p,'button',cls,text);b.type='button';b.onclick=fn;return b;
  }
  function row(title,help){
    const part=el(pane,'div','pref-row'),copy=el(part,'div','pref-copy');
    el(copy,'strong','',title);if(help)el(copy,'p','',help);return part;
  }
  function hint(text){
    const n=el(pane,'p','pref-help',text);icon(n,'info')
  }
  function watch(sync){controls.push(sync);sync()}
  function toggle(key,title,help){
    const b=button(row(title,help),'','pref-toggle',()=>update({[key]:!value[key]}));
    b.setAttribute('role','switch');b.setAttribute('aria-label',title);
    watch(()=>b.setAttribute('aria-checked',String(value[key])));
  }
  function select(key,title,help,labels){
    const s=el(row(title,help),'select','pref-choice');s.setAttribute('aria-label',title);
    const values=choices[key].slice();
    if(typeof values[0]==='number')values.sort((a,b)=>a-b);
    values.forEach(k=>{const o=el(s,'option','',labels(k));o.value=String(k)});
    s.onchange=()=>update({[key]:values[s.selectedIndex]});
    watch(()=>{
      s.value=String(value[key]);
      if(key==='columns')s.disabled=value.view==='list';
    })
  }
  function segments(key,title,help,labels,change){
    const part=row(title,help),set=el(part,'div','pref-segments');
    set.setAttribute('role','group');set.setAttribute('aria-label',title);
    choices[key].forEach((v,i)=>{
      const b=button(set,labels[i],'',()=>{update({[key]:v});change?.()});
      watch(()=>b.setAttribute('aria-pressed',String(value[key]===v)));
    });
    return part
  }
  function link(name,help,target){
    const b=button(row(name,help),'打开','pref-link',()=>{dismiss();options.navigate(target)});
    b.setAttribute('aria-label','打开'+name);icon(b,'go')
  }
  function appearance(){
    const sample=el(pane,'div','pref-sample');
    const graph=el(sample,'div','pref-graph');
    graph.setAttribute('aria-hidden','true');
    const line=el(graph,'div','pref-track');
    el(line,'i');el(line,'i');el(line,'i');
    const inset=el(graph,'div','pref-sketch');
    el(inset,'i');el(inset,'i');el(inset,'i');
    const preview=el(sample,'div','pref-demo');
    el(preview,'strong','','切换预览');
    const message=el(preview,'span');
    const swap=()=>graph.classList.toggle('pref-alt');
    const play=button(preview,'试一试','pref-try',swap);
    play.setAttribute('aria-label','预览界面切换');icon(play,'play');
    watch(()=>{message.textContent=document.documentElement.dataset.motion==='reduce'?'当前以直接切换为主':'查看进入和返回的效果'});
    const group=el(row('强调色','选中项、主要操作和画布重点'),'div','pref-swatches');
    group.setAttribute('role','group');group.setAttribute('aria-label','强调色');
    const labels=['陶橙','松绿','靛蓝','石墨'];
    choices.accent.forEach((color,i)=>{
      const b=button(group,'','pref-color',()=>update({accent:color}));
      b.dataset.accent=color;b.title=labels[i];b.setAttribute('aria-label',labels[i]);icon(b,'tick');
      watch(()=>b.setAttribute('aria-pressed',String(color===value.accent)))
    });
    segments('density','界面密度','调整导航、列表和卡片间距',['标准','紧凑']);
    segments('motion','动画效果','跟随系统时尊重系统的减少动态效果偏好',['轻盈','跟随系统','减少动效'],swap);
  }
  function section(title){el(pane,'h3','pref-section',title)}
  function paint(){
    root.querySelector('#prefTitle').textContent=tabs[active];
    for(const b of root.querySelectorAll('[data-group]')){
      const on=b.dataset.group===active;
      b.setAttribute('aria-selected',String(on));b.tabIndex=on?0:-1;
    }
    controls=[];
    pane.setAttribute('aria-labelledby','pref-'+active);pane.replaceChildren();pane.scrollTop=0;
    // 只对刚进入的内容做一次短过渡，指针停留和表单编辑时不触发动画循环。
    if(document.documentElement.dataset.motion==='full')pane.animate?.(
      [{opacity:.25,transform:'translateY(5px)'},{opacity:1,transform:'translateY(0)'}],
      {duration:185,easing:'cubic-bezier(.16,.83,.27,1)'});
    if(active==='appearance')appearance();
    else if(active==='workspace'){
      const targets={last:'上次查看的画布',library:'项目库',git:'Git 画布'};
      section('启动');
      select('startup','启动时打开','下一次启动界面时生效',k=>targets[k]);
      section('项目库');
      segments('view','项目库视图','与项目库中的视图切换同步',['卡片','列表']);
      select('columns','每行卡片数','卡片视图可按 Ctrl 滚动调整，小窗口会自动减少列数',n=>n+' 列');
      toggle('common','常用项目','在侧栏显示常用和置顶项目');
      section('画布');
      toggle('map','画布小地图','在发展路线和 Git 画布中显示定位缩略图');
    }else if(active==='media'){
      toggle('muted','默认静音','仅影响软件内的播放，不改变系统音量');
      select('speed','默认播放速度','用于视频详情和双版对比',n=>n+'×');
      toggle('waveform','视频音轨波形','关闭后跳过视频波形解码，纯音频仍显示波形');
      toggle('blur','切换窗口时暂停','离开当前窗口后暂停播放，返回时手动继续');
      hint('播放偏好下次打开预览时生效。打开批注列表或切回对比页时，会读取最新批注。');
    }else if(active==='updates'){
      window.canvasUpdates.mount({pane,el,button,row,icon});
    }else if(active==='safety'){
      const message=el(pane,'div','up-error');message.hidden=true;
      if(window.__TAURI__?.core)window.__TAURI__.core.invoke('backup_preferences_status').then(text=>{
        if(text&&message.isConnected){message.setAttribute('role','alert');message.textContent=text;message.hidden=false}
      }).catch(()=>{});
      link('任务与存档','核对当前工作树、存档模式和暂停状态','tasks');
      link('备份与恢复','核对保护范围、备份和恢复演练结果','protect');
      link('Dot 管理中心','查看待办、检查记录和巡检偏好','dot');
      link('已忽略项目','查看和恢复被隐藏的项目','hidden');
      link('整理记录','查看扫描和归类历史','log');
      hint(window.canvasOfficial?'备份和任务权限按项目管理。修改界面设置不会扩大目录范围或启用云端任务。':'独立试用只操作本包内的模拟项目。修改显示偏好不会改变写入权限或安排云端任务。');
    }else if(active==='keys'){
      const table=el(pane,'div','pref-keys');
      for(const [title,keys] of [['打开设置','Ctrl ,'],['搜索项目或版本','Ctrl F'],['收起或展开侧栏','Ctrl B'],['任务与存档','Ctrl J'],['沿版本线浏览','← →'],['切换相邻路线','↑ ↓'],['下一处文稿差异','F7'],['上一处文稿差异','Shift F7'],['对比页播放或暂停','空格'],['对比页逐帧浏览','← →'],['对比页添加批注','M'],['退出当前面板','Esc']]){
        const keyRow=el(table,'div','pref-hotkey',title);
        const group=el(keyRow,'span');
        for(const k of keys.split(' '))el(group,'kbd','',k);
      }
    }else if(active==='about'){
      const about=el(pane,'div','pref-about');
      icon(el(about,'div','pref-brand'),'brand');
      const text=el(about,'div','pref-product');
      el(text,'strong','','版本画布');
      const edition=window.canvasOfficial?'正式渠道':window.canvasPortable?'空库预览':'独立开发版';
      el(text,'p','pref-version',window.canvasVersionLabel(window.canvasVersion)+'  ·  '+edition+'  ·  Windows x64');
      button(about,'软件更新','pref-link',()=>choose('updates',true));
      section('运行方式');
      row('关闭主窗口','程序会留在托盘。空闲约一分钟后释放界面资源，未提交的表单会保留。');
      row('只启动后台','使用 --tray 参数启动。如需彻底退出，请使用托盘菜单。');
    }
  }
  function choose(key,clear=false){
    if(clear){
      search.value='';clearSearch.hidden=true;
      for(const b of nav.children)b.hidden=false
    }
    if(!empty.hidden){empty.hidden=true;pane.hidden=false;root.querySelector('#prefTitle').textContent=tabs[active]}
    if(active!==key){active=key;paint()}
    const q=search.value.trim().toLowerCase();
    let hit;
    for(const row of pane.querySelectorAll('.pref-row,.pref-hotkey')){
      const matched=!!q&&row.textContent.toLowerCase().includes(q);
      row.classList.toggle('pref-hit',matched);
      if(matched&&!hit)hit=row
    }
    if(hit)hit.scrollIntoView?.({block:'nearest'});
    else pane.scrollTop=0;
    if(clear)nav.querySelector('[aria-selected=true]').focus({preventScroll:true})
  }
  function filter(){
    const q=search.value.trim().toLowerCase();
    clearSearch.hidden=!search.value;
    for(const b of nav.children){
      const key=b.dataset.group;
      b.hidden=!!q&&!(tabs[key]+' '+keywords[key]).toLowerCase().includes(q)
    }
    const first=nav.querySelector('button:not([hidden])');
    if(!first){
      empty.hidden=false;pane.hidden=true;
      root.querySelector('#prefTitle').textContent='搜索结果';
      return
    }
    choose(nav.querySelector('[aria-selected=true]:not([hidden])')?.dataset.group||first.dataset.group)
  }
  function open(which='appearance'){
    if(!root||document.querySelector('dialog[open]:not(#preferences)'))return;
    return options.openSettings?.(Object.hasOwn(tabs,which)?which:'appearance')
  }
  function dismiss(){
    if(!root?.open||root.inert)return;
    root.close();
    root.hidden=true;
    root.replaceChildren();
    controls=[];info=reset=undo=pane=nav=search=clearSearch=empty=null;
    if(previousFocus?.isConnected&&previousFocus!==document.body)previousFocus.focus({preventScroll:true});
    previousFocus=null
  }
  function render(which='appearance'){
    const key=Object.hasOwn(tabs,which)?which:'appearance';
    if(root.open){if(!root.inert)choose(key,true);return}
    active=key;previousFocus=document.activeElement;
    root.replaceChildren();root.hidden=false;
    const side=el(root,'div','pref-side');
    const field=el(side,'div','pref-search');icon(field,'search');
    search=el(field,'input');search.type='text';search.placeholder='搜索设置';search.autocomplete='off';
    search.setAttribute('aria-label','搜索设置');
    clearSearch=button(field,'','pref-clear',()=>{search.value='';filter();search.focus()});
    clearSearch.hidden=true;clearSearch.setAttribute('aria-label','清空搜索');icon(clearSearch,'close');
    nav=el(side,'div','pref-nav');
    nav.setAttribute('role','tablist');nav.setAttribute('aria-label','设置分类');nav.setAttribute('aria-orientation','vertical');
    for(const [id,title] of Object.entries(tabs)){
      const b=button(nav,title,'pref-tab',()=>choose(id));b.dataset.group=id;
      icon(b,id);b.id='pref-'+id;b.setAttribute('role','tab');b.setAttribute('aria-controls','prefContent');
      if(id===key)b.autofocus=true
    }
    search.oninput=e=>{if(!e.isComposing)filter()};
    search.addEventListener('compositionend',filter);
    search.onkeydown=e=>{
      if(e.isComposing||e.keyCode===229)return;
      if(e.key==='ArrowDown'||e.key==='Enter'){
        e.preventDefault();nav.querySelector('[aria-selected=true]:not([hidden])')?.focus()
      }
    };
    nav.onkeydown=e=>{
      if(e.isComposing||e.ctrlKey||e.metaKey||e.altKey)return;
      const buttons=Array.from(nav.children).filter(b=>!b.hidden);
      const i=buttons.findIndex(b=>b.dataset.group===active),n=buttons.length;
      const index={Home:0,End:n-1,ArrowUp:(i+n-1)%n,ArrowDown:(i+1)%n}[e.key];
      if(!Number.isInteger(index)||!n)return;
      e.preventDefault();e.stopPropagation();choose(buttons[index].dataset.group);buttons[index].focus()
    };
    const tools=el(side,'div','pref-actions');
    reset=button(tools,'恢复界面默认值','pref-reset',()=>{
      if(undo){const previous=undo;undo=null;update(previous);reset.lastChild.nodeValue='恢复界面默认值'}
      else{undo=value;update(sanitize({}),true);reset.lastChild.nodeValue='撤销恢复'}
    });
    undo=null;icon(reset,'reset');
    const main=el(root,'div','pref-main');
    const header=el(main,'div','pref-heading');
    el(header,'h2').id='prefTitle';
    info=el(header,'span','pref-saved',error?'未能保存，仅本次有效':'');
    info.setAttribute('role','status');
    const close=button(header,'','pref-close',dismiss);icon(close,'close');
    close.setAttribute('aria-label','关闭设置');close.title='关闭设置 · Esc';
    pane=el(main,'div','pref-pane');pane.setAttribute('role','tabpanel');pane.id='prefContent';pane.tabIndex=0;
    empty=el(main,'p','pref-empty','没有找到匹配的设置，试试其他关键词。');empty.hidden=true;empty.setAttribute('role','status');
    paint();root.showModal()
  }
  function bind(params){
    options=params;root=document.getElementById('preferences');
    const git=document.getElementById('gitSettings');
    if(git){if(!git.querySelector('svg'))icon(git,'cog');git.onclick=()=>open()}
    const outside=e=>{
      const b=root.getBoundingClientRect();
      return e.target===root&&(e.clientX<b.left||e.clientX>=b.right||e.clientY<b.top||e.clientY>=b.bottom)
    };
    let pressed=false;
    root.onpointerdown=e=>{pressed=e.button===0&&outside(e)};
    root.onclick=e=>{if(pressed&&outside(e))dismiss();pressed=false};
    root.oncancel=e=>{e.preventDefault();dismiss()};
    if(!bound)window.addEventListener('keydown',e=>{
      if(e.isComposing||e.keyCode===229||e.altKey||e.shiftKey||!e.ctrlKey)return;
      if(root.open&&e.key?.toLowerCase()==='f'){
        e.preventDefault();e.stopImmediatePropagation();search.focus();search.select()
      }else if(e.code==='Comma'&&!document.querySelector('dialog[open]')){
        e.preventDefault();e.stopImmediatePropagation();open()
      }
    },true);
    bound=true;
  }
  let bound=false;
  return {get current(){return value},get canUndo(){return !!undo},update,open,render,dismiss,bind,icon,sanitize};
})();
if(typeof module!=='undefined'&&module.exports)module.exports=canvasSettings;
