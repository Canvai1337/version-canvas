'use strict';
/* 装了新版就自动换过去（one.rs 负责新旧交接）。只在空闲时换，换完回到原来的样子 */
let still=performance.now(),renewing=false;
for(const t of['pointerdown','pointermove','wheel','keydown'])addEventListener(t,()=>still=performance.now(),{capture:true,passive:true});
/* 空闲：没有操作在做，没开弹窗，鼠标键盘停了 10 秒 */
const idle=()=>!working&&!busyCalls&&!scanning&&!dr&&!flying&&!document.querySelector('dialog[open]')&&$('menu').hidden&&performance.now()-still>1e4;
async function renew(){if(renewing)return;renewing=true;let ready=false;
  try{if(!await call('newer')||!idle())return;await call('prepare');ready=true;
    if(idle()){working='正在换到新版';bar();if(await call('hand_over',{state:keep()}))return}
    await call('not_now')}
  catch(e){toast(String(e))}
  finally{renewing=false;if(ready&&working){working=false;bar()}}}
/* 要带过去的：项目、看到哪里、选中的、搜的字、还能撤销的那一步 */
const keep=()=>({path:repo.path,view:{...view},sel:sel?.h,spot,q:$('q').value,undos:[...undos],hidden:showHidden});
/* 开着的时候什么都没有；接班的在这里等旧版让位，再摆成原来的样子 */
async function arrive(){const s=await call('arrive');if(!s)return;
  try{if(s.path){undos.clear();for(const[k,v]of s.undos)undos.set(k,v);showHidden=s.hidden;listed='';await loadAutos();list();
    open(repos.find(r=>r.path===s.path)||repo);$('world').classList.remove('intro');if(s.q){$('q').value=s.q;$('q').oninput()}
    if(s.spot)pickPoint(s.spot.h,s.spot.all);else if(s.sel&&G.by.has(s.sel))pick(G.by.get(s.sel));
    stopFly();measure();view=s.view;apply()}}
  finally{await call('arrived');measure();shape();apply();toast(`已更新到 ${await window.__TAURI__.app.getVersion()}`)}}
