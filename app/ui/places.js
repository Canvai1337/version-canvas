'use strict';
// 原生选目录或粘贴路径均先生成只读预览。确认时让后端复核路径和旧版配置。
window.createPlaces=({modal,btn,box,bottom,line,explanation,dialog,registered})=>{
  const request=(action,extra={})=>call('places',{request:{action,...extra}});
  const official=window.canvasOfficial;
  document.title=official?'版本画布':'版本画布 · 空库预览';
  function actions(parent,secondary=false){
    const block=box(parent,'pl-actions');
    btn(block,'选择项目目录',()=>open(false),'folder',secondary?'pl-add':'lc-primary pl-add');
    btn(block,'从旧版导入',()=>open(true),'clock','pl-import');
    return block
  }
  function sketch(body){
    const art=box(body,'pl-sketch');
    art.setAttribute('aria-hidden','true');
    // 与画布相同的节点与支线语义；示意图不生成任何项目记录。
    art.innerHTML='<svg viewBox="0 0 280 110" fill="none"><path d="M14 65H266M92 65C126 65 124 28 155 28H206C234 28 225 65 266 65" stroke="currentColor" stroke-width="2"/><g stroke="currentColor" stroke-width="2" fill="var(--vc-bg)"><circle cx="41" cy="65" r="5"/><circle cx="92" cy="65" r="6"/><circle cx="153" cy="65" r="5"/><circle cx="206" cy="65" r="5"/><circle cx="155" cy="28" r="5"/><circle cx="206" cy="28" r="8" fill="var(--vc-accent)"/></g></svg>';
  }
  function welcome(host,data,openScan){
    const hasRoots=data.roots.length>0,scanning=data.scan.state==='running';
    const wrap=box(host,'pl-empty');
    const body=box(wrap,'pl-welcome');
    sketch(body);
    if(scanning){
      h('h1','','正在整理项目',body);
      explanation(body,'已检查 '+data.scan.visited+' 个目录，整理完成后会在这里打开画布。');
      btn(body,'查看整理进度',openScan,'scan');
      return
    }
    h('h1','',hasRoots?'还没有找到项目':'从一个项目开始',body);
    explanation(body,hasRoots?'可以添加其他目录，或在「发现与整理」里核对已登记的位置。':'选择已有文件夹，沿画布查看版本和支线。原文件会留在原处。');
    actions(body);
    h('p','pl-limit',official?'只索引你确认的目录，连接 Git 前会再核对。':'独立预览只读取本包「模拟原件」内的目录',body);
  }
  function open(legacy){
    const body=modal(legacy?'从旧版导入':'添加项目目录');
    const form=h('form','pl-form','',body);
    explanation(form,legacy?'选择旧版程序所在的文件夹。只读取版本信息、扫描清单和备份设置。':'选择一个项目或包含多个项目的目录。确认范围后才会建立只读索引。');
    const row=line(form);
    const field=h('input','pl-path','',row);
    field.type='text';field.placeholder='选择或粘贴文件夹路径';field.setAttribute('aria-label','文件夹路径');
    const browse=btn(row,'浏览',async()=>run(async()=>{
      const selected=await call('pick_folder',{title:legacy?'选择旧版所在文件夹':'选择项目文件夹'});
      if(selected&&form.isConnected){field.value=selected;reset()}
    }),'folder');
    const info=box(form,'pl-summary');info.hidden=true;
    const warn=h('p','pl-warn','',form);warn.setAttribute('role','alert');warn.hidden=true;
    const controls=bottom();
    const cancel=btn(controls,'取消',()=>dialog.close());
    const accept=btn(controls,'预览范围',()=>form.requestSubmit(),null,'lc-primary pl-confirm');
    let current=null,working=false;
    function reset(){
      current=null;info.replaceChildren();info.hidden=true;warn.hidden=true;
      accept.querySelector('span').textContent='预览范围';
      accept.disabled=!field.value.trim();
    }
    field.oninput=reset;reset();field.focus();
    async function run(fn){
      if(working)return;
      working=true;warn.hidden=true;
      field.disabled=browse.disabled=cancel.disabled=accept.disabled=true;
      try{await fn()}catch(error){
        reset();warn.textContent=String(error);warn.hidden=false;
      }finally{
        field.disabled=browse.disabled=cancel.disabled=false;accept.disabled=!field.value.trim();working=false
      }
    }
    form.onsubmit=e=>{
      e.preventDefault();
      run(async()=>{
        if(current){
          dialog.inert=true;
          try{await request('confirm',{token:current.token});await registered()}
          finally{dialog.inert=false}
          return
        }
        const plan=await request('preview',{legacy,path:field.value.trim().replace(/^"|"$/g,'')});
        if(!form.isConnected)return;
        current=plan;info.hidden=false;info.replaceChildren();
        h('strong','',legacy?'V'+plan.version+' · '+plan.places.length+' 个扫描位置':'将登记以下位置',info);
        const list=box(info,'pl-list');
        for(const p of plan.places){
          const item=box(list,'pl-item');
          h('span','',p.path,item);
          h('small',p.offline?'pl-offline':'',p.offline?'离线，保留位置':'可读取',item);
        }
        if(legacy){
          explanation(info,'原版有 '+plan.auto+' 个自动备份项目、'+plan.copied+' 条复制记录。原设置会留作参考，自动备份保持关闭。');
          if(plan.backup)explanation(info,'原备份位置　'+plan.backup);
        }
        explanation(info,'仅建立索引，不初始化仓库，不修改原项目。');
        accept.querySelector('span').textContent=legacy?'确认导入':'确认添加';
        accept.focus();
      })
    }
  }
  async function gitAccess(p,disconnect,done){
    const d=modal(disconnect?'断开 Git 连接':'连接 Git 历史');
    h('strong','',p.name,d);
    explanation(d,disconnect?'停止检查这些工作树，保留任务、存档、Git 引用和文件索引。再次连接会回到 B 模式。':
      '确认你信任这个仓库。连接后会在本机读取 Git 状态和历史，可以手动存档、开线和切换分支。自动提交默认关闭。');
    const list=box(d,'pl-list');
    const warning=h('p','pl-warn','',d);
    const controls=bottom();btn(controls,'取消',()=>dialog.close());
    const accept=btn(controls,disconnect?'断开连接':'信任并连接',null,'tree','lc-primary pl-connect');
    accept.disabled=true;
    try{
      const plan=disconnect?{paths:p.gitPaths}:await request('previewGit',{project:p.id});
      if(!d.isConnected||!dialog.open)return;
      for(const path of plan.paths)h('div','pl-item',path,list);
      accept.disabled=false;
      accept.onclick=async()=>{
        if(accept.disabled)return;
        accept.disabled=true;dialog.inert=true;
        try{
          const result=await request(disconnect?'disconnectGit':'connectGit',{project:p.id,token:plan.token,paths:plan.paths});
          dialog.close();p.gitPaths=result.paths;done()
        }catch(e){warning.textContent=String(e)}finally{dialog.inert=false}
      }
    }catch(e){warning.textContent=String(e)}
  }
  return {actions,welcome,open,gitAccess,sketch}
};
