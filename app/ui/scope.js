'use strict';
(()=>{
  const get=s=>document.querySelector(s);
  const status=get('.scope-status'),review=get('.scope-review'),confirm=get('.scope-confirm');
  let token=null;
  function reset(){
    token=null;get('.review').hidden=confirm.hidden=true;
    review.textContent='核对本机记录';review.classList.add('primary');
  }
  async function request(action){
    if(review.disabled)return;
    review.disabled=confirm.disabled=true;
    status.textContent='正在核对…';status.classList.remove('error');
    try{
      if(action==='review'){
        const plan=await window.__TAURI__.core.invoke('scope_review');
        token=plan.token;
        const list=get('ul');list.replaceChildren();
        for(const item of plan.rows){
          const li=document.createElement('li'),head=document.createElement('div');
          head.className='position';
          const name=document.createElement('strong');name.textContent=item.name;
          const state=document.createElement('span');
          state.textContent=item.online?'原位置已核对':'离线或位置有变化';
          state.className=item.online?'online':'offline';
          const path=document.createElement('div');path.className='location';path.textContent=item.path;
          head.append(name,state);li.append(head,path);list.append(li);
        }
        get('.explain').textContent=(plan.preserve?'现有清单将另存保留。':'将新建清单。')+
          '只恢复上面的位置记录。离线位置保留原身份，Git 需重新连接。项目文件、任务和备份保持原样。';
        status.textContent='';get('.review').hidden=confirm.hidden=false;
        review.textContent='返回';review.classList.remove('primary');
      }else{
        const saved=await window.__TAURI__.core.invoke('scope_restore',{token});
        token=null;
        get('h1').textContent='项目范围已恢复';
        get('.intro').textContent='请关闭此窗口，重新打开版本画布。需要 Git 历史时，请在对应项目中重新核对连接。';
        get('.review').hidden=get('.actions').hidden=true;
        status.classList.add('scope-restored');
        status.textContent=saved?'原清单保留在「本机数据」中的 '+saved:'已新建清单并核对内容。';
      }
    }catch(error){
      reset();status.classList.add('error');status.textContent=String(error)
    }finally{
      review.disabled=confirm.disabled=false;
      if(!confirm.hidden)confirm.focus()
    }
  }
  review.onclick=()=>{if(token)reset();else request('review')};
  confirm.onclick=()=>{if(token)request('restore')};
})();
