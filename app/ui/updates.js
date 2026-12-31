'use strict';
// 页面只读取状态、发送用户动作。版本、目标和下载地址均由后端决定。
window.canvasUpdates=(()=>{
  let refresh,freezing=false;
  const request=(action,extra={})=>window.__TAURI__.core.invoke('software_update',{request:{action,...extra}});
  function impediment(manual){
    if(document.querySelector('#comparisonHost:not([hidden])'))return 'review';
    if(document.querySelector('dialog[open]:not(#preferences)')||typeof taskPane!=='undefined'&&taskPane.hasDraft())return 'draft';
    if(typeof working==='undefined'||document.readyState!=='complete'||working||busyCalls||scanning||
        dr||flying||taskPane.busy()||document.querySelector('[aria-busy=true]'))return 'operation';
    if(!manual&&(performance.now()-still<15000||document.activeElement?.matches('textarea,input,[contenteditable=true]')))return 'using';
    return '';
  }
  async function install(manual,version){
    if(freezing)return;
    const why=impediment(manual);
    if(why){await request('wait',{reason:why});return}
    freezing=true;
    const prior=document.body.inert;
    const settings=document.querySelector('#preferences[open]');
    if(settings)settings.inert=true;
    document.body.inert=true;
    const note=document.createElement('div');
    note.className='up-freeze';note.textContent='正在保存快照并准备更新…';note.setAttribute('role','status');
    (settings||document.documentElement).append(note);
    let leaving=false;
    try{
      const result=await request('install',{version,manual});
      leaving=result.installing;
    }finally{
      if(!leaving){note.remove();document.body.inert=prior;if(settings)settings.inert=false;freezing=false;refresh?.()}
    }
  }
  window.addEventListener('canvas-try-update',async()=>{
    try{
      const status=await request('status');
      if(status.state.pending&&!status.installing)await install(false,status.state.pending.version);
    }catch{refresh?.()}
  });
  const stamp=t=>t?new Date(t*1000).toLocaleString('zh-CN',{month:'short',day:'numeric',hour:'2-digit',minute:'2-digit'}):'尚未检查';
  const modes={
    notify:['仅通知有新版本','每天检查一次。由你决定是否下载和安装。'],
    auto:['自动下载并安装','每天检查一次。验证通过后，等任务结束且没有未提交的内容时安装。'],
    manual:['手动检查','仅在你点击「立即检查」时连接 GitHub。']
  };
  function mount({pane,el,button,row,icon}){
    const top=el(pane,'div','up-top');
    const mark=el(top,'div','up-mark');icon(mark,'refresh');
    const copy=el(top,'div','pref-copy');
    const title=el(copy,'strong','','正在读取更新设置');
    const version=el(copy,'p'),last=el(copy,'p');
    title.setAttribute('role','status');
    const check=button(top,'立即检查','up-check',()=>send('check'));
    const error=el(pane,'p','up-error');error.hidden=true;error.setAttribute('role','alert');
    const details=el(pane,'div','up-details');details.hidden=true;
    const modeRow=row('更新方式','选择什么时候检查和安装。');
    const select=el(modeRow,'select','pref-choice');
    select.setAttribute('aria-label','更新方式');
    for(const [v,[name]] of Object.entries(modes))el(select,'option','',name).value=v;
    select.onchange=()=>send('mode',{mode:select.value});
    const sources=row('更新来源','仅向 GitHub 查询公开发行信息，不发送项目或任务内容。');
    button(sources,'官方发布页','pref-link',()=>send('releases'));
    const notice=el(pane,'p','pref-help');notice.hidden=true;
    let busy=false,pending=false,current;
    function display(status){
      current=status;
      const s=status.state,r=s.result,c=r?.candidate;
      const skip=c&&c.version===s.skipped;
      const reason=typeof s.failure==='object'&&s.failure?Object.keys(s.failure)[0]:s.failure;
      const problem={invalid:'发布信息不完整',ambiguous:'存在多个同版更新包',offline:'暂时连不上 GitHub',timeout:'检查超时',limited:'检查过于频繁',signature:'签名校验失败'}[reason];
      const result={latest:'已是最新版本',noPackage:'暂无适用的更新包',empty:'尚无公开发布',available:skip?'已跳过本版':'有新版本可用'}[r?.kind];
      const loading=status.progress!=null;
      const later=s.pending?.after>Date.now()/1000;
      const transition=s.transition;
      const outcome={success:'已更新至 '+window.canvasVersionLabel(status.version),recovered:'上次更新已恢复',rollback:'已回退到 '+window.canvasVersionLabel(status.version),blocked:'安装已暂停'}[transition?.phase];
      title.textContent=status.checking?'正在检查更新…':loading?(status.progress===100?'正在校验程序…':'正在下载  '+status.progress+'%'):
        s.pending?(later?'已推迟到 '+stamp(s.pending.after):status.waiting||'已校验，空闲时安装'):s.download_error?'下载未完成':problem||outcome||result||'可以检查更新';
      version.textContent='当前版本  '+window.canvasVersionLabel(status.version)+'  ·  '+(status.channel==='stable'?'正式渠道':'独立试用渠道')+'  ·  Windows x64';
      last.textContent='上次成功检查  '+stamp(s.checked);
      top.dataset.state=status.checking?'checking':problem?'error':r?.kind||'idle';
      error.textContent=status.error||s.download_error||transition?.reason||(problem?(reason==='limited'?'请在 '+stamp(s.next)+' 后重试。':'未能完成检查，请稍后重试。'):'');
      error.hidden=!error.textContent;
      select.value=s.mode;
      modeRow.querySelector('p').textContent=modes[s.mode][1];
      notice.hidden=status.installable;
      notice.replaceChildren();
      if(!status.installable){
        notice.textContent='此版本不支持自动安装。请到官方发布页手动下载，解压到新文件夹后使用。';
        icon(notice,'info')
      }
      // 进度变化只更新文字和进度条，保留选择、滚动位置和键盘焦点。
      const key=JSON.stringify([c,!!s.pending,later,skip,loading,s.download_error,problem,status.installable]);
      if(details.dataset.view===key){
        const progress=details.querySelector('progress');
        if(progress)progress.value=status.progress;
        return
      }
      details.dataset.view=key;
      details.replaceChildren();details.hidden=!c;
      if(c){
        el(details,'strong','',window.canvasVersionLabel(c.version));
        el(details,'span','',new Date(c.published).toLocaleDateString('zh-CN')+'  ·  '+(c.size/1048576).toFixed(1)+' MB');
        el(details,'p','',c.notes||'请在官方发布页查看变更。');
        if(loading){
          const bar=el(details,'progress');bar.setAttribute('aria-label','下载进度');bar.max=100;bar.value=status.progress;
        }
        const actions=el(details,'div','up-actions');
        if(loading||s.pending){
          if(s.pending)button(actions,'立即安装','up-check',()=>install(true,c.version).catch(e=>{error.textContent=String(e);error.hidden=false}));
          if(s.pending&&!later)button(actions,'稍后安装','pref-link',()=>send('later'));
          button(actions,loading?'取消下载':'取消待安装','pref-link',()=>send('cancel'));
        }else{
          if(status.installable&&!skip&&!problem)button(actions,s.download_error||transition?.phase==='rollback'?'立即重试':'下载并安装','up-check',()=>send('download',{version:c.version}));
          button(actions,skip?'取消跳过':'跳过本版','pref-link',()=>send('skip',{version:c.version,undo:skip}));
        }
      }
    }
    function sync(){
      check.disabled=busy||!!current?.checking||current?.progress!=null||!!current?.state.pending;
      select.disabled=busy||!current||current.readOnly;
      for(const b of details.querySelectorAll('button'))b.disabled=busy||current?.checking||current?.readOnly;
    }
    async function send(action,extra={}){
      if(busy){if(action==='status')pending=true;return}
      busy=true;sync();
      try{
        const state=await window.__TAURI__.core.invoke('software_update',{request:{action,...extra}});
        if(top.isConnected)display(state);
      }catch(e){
        if(current)display(current);else title.textContent='更新服务暂不可用';
        error.textContent=String(e);error.hidden=false;
      }finally{
        busy=false;sync();
        if(pending&&top.isConnected){pending=false;send('status')}
      }
    }
    refresh=()=>{if(top.isConnected&&!pane.closest('[hidden]'))send('status')};
    document.querySelector('[data-place="settings"]')?.removeAttribute('data-update');
    send('status');
  }
  window.addEventListener('canvas-update-notice',()=>{
    const link=document.querySelector('[data-place="settings"]');
    if(link&&!document.querySelector('#preferences:not([hidden]) .up-top'))link.dataset.update='新版本';
    refresh?.()
  });
  window.addEventListener('canvas-update-change',()=>refresh?.());
  window.addEventListener('canvas-open-updates',()=>canvasSettings.open('updates'));
  window.addEventListener('focus',()=>refresh?.());
  return {mount};
})();
