'use strict';

/* 审片时间一律用秒。逐帧优先使用样本提供的媒体时间，只有固定帧率才可从帧率直接推算。 */
const comparisonTools = (()=>{
  const clamp=(n,a=0,b=1)=>Math.max(a,Math.min(b,Number(n)||0));
  function clock(t){
    const ms=Math.round(Math.max(0,Number(t)||0)*1000);
    return String(Math.floor(ms/60000)).padStart(2,'0')+':'+String(Math.floor(ms/1000)%60).padStart(2,'0')+'.'+String(ms%1000).padStart(3,'0');
  }
  function parseClock(value){
    const parts=value.trim().split(/[:：]/);
    if(!/^\d+(\.\d{1,3})?$/.test(parts.at(-1))||parts.length>3||parts.slice(0,-1).some(p=>!/^\d+$/.test(p))||parts.slice(1).some(p=>Number(p)>=60))return null;
    const seconds=parts.reduce((t,p)=>t*60+Number(p),0);
    return Number.isFinite(seconds)?seconds:null;
  }
  function frame(item,t,duration=item.duration){
    const list=item.frameTimes;
    if(!list?.length){
      if(!(item.fps>0))return null;
      const i=Math.floor(Math.max(0,t)*item.fps+.00001);
      return duration>0?Math.min(i,Math.max(0,Math.ceil(duration*item.fps-1e-6)-1)):i;
    }
    let a=0,b=list.length;
    while(a<b){
      const mid=(a+b)>>1;
      if(list[mid]<=t+.000001)a=mid+1;else b=mid;
    }
    return Math.max(0,a-1);
  }
  function step(item,t,dir,duration){
    const list=item.frameTimes;
    if(list?.length)return list[clamp(frame(item,t)+dir,0,list.length-1)];
    if(!item.fps)return clamp(t+dir*.1,0,duration);
    const last=Math.max(0,Math.ceil(duration*item.fps-1e-6)-1);
    return clamp(frame(item,t,duration)+dir,0,last)/item.fps;
  }
  // WebView2 可把分数秒向下截到整微秒。仅向解码器发送帧内时刻，
  // 时间轴、步进和批注仍使用精确的样本起点。偏移不得越过下一帧。
  function decodeAt(item,t,duration){
    if(!item?.frameTimes?.length||!(t>0)||t>=duration)return t;
    const index=frame(item,t),start=item.frameTimes[index],end=item.frameTimes[index+1]??duration;
    if(!(end>start)||Math.abs(start-t)>.000001)return t;
    return start+Math.min(.00001,(end-start)/4)
  }
  // 播放器停在 duration 时画面仍是最后一帧。标记只能落在半开时间范围内。
  function markTime(item,t,duration){
    const end=item.duration>0&&duration>0?Math.min(item.duration,duration):duration;
    if(!(end>0)||t<end)return Math.max(0,t);
    if(item.frameTimes?.length)return item.frameTimes[frame(item,end)]??0;
    return item.fps>0?frame(item,end,end)/item.fps:Math.max(0,end-.001);
  }
  function shotAt(item,t){
    return [...(item.shots||[])].reverse().find(s=>(s.time??s.start)<=t+.000001&&(s.end==null||t<s.end));
  }
  function mapMark(mark,item){
    if(mark.mediaId===item.id&&(!mark.fingerprint||mark.fingerprint===item.fingerprint))return {time:mark.time,original:true};
    const matches=mark.shot?(item.shots||[]).filter(s=>(s.id||s.shot)===mark.shot):[];
    if(matches.length!==1)return null;
    const s=matches[0],start=s.time??s.start??0;
    const t=start+Math.max(0,mark.time-(mark.shotTime??mark.time));
    return {time:typeof s.end==='number'&&t>=s.end?start:t,original:false};
  }
  function rect(a,b){
    const [x0,y0]=a.map(x=>clamp(x)), [x1,y1]=b.map(x=>clamp(x));
    return {x:Math.min(x0,x1),y:Math.min(y0,y1),w:Math.abs(x1-x0),h:Math.abs(y1-y0)};
  }
  function fit(pw,ph,mw,mh){
    const ratio=mw>0&&mh>0?Math.min(pw/mw,ph/mh):1;
    const w=mw>0?mw*ratio:pw,h=mh>0?mh*ratio:ph;
    return {x:(pw-w)/2,y:(ph-h)/2,w,h};
  }
  // 对齐后的 B 时刻固定为 A 加偏移量。超出两片重合段落时只显示无对应画面提示。
  function paired(side,t,offset,duration){
    const raw=side===0?t+offset:t-offset;
    return {t:clamp(raw,0,duration),outside:raw<-.0001||raw>=duration+.0001};
  }
  function peaks(samples,bins){
    const out=[];
    for(let i=0;i<bins;i++){
      const a=Math.floor(i*samples.length/bins),b=Math.floor((i+1)*samples.length/bins);
      let v=0;for(let j=a;j<b;j++)v=Math.max(v,Math.abs(samples[j]));
      out.push(v);
    }
    return out;
  }
  return {clamp,clock,parseClock,frame,step,decodeAt,markTime,shotAt,mapMark,rect,fit,paired,peaks};
})();

function createCompare(ctx){
  const {host}=ctx;
  const {clamp,clock,parseClock,frame,step,markTime,shotAt,mapMark,rect,fit,paired,peaks}=comparisonTools;
  const icons={
    back:'M20 12H4m7-7-7 7 7 7',play:'M6 4l13 8-13 8Z',pause:'M8 5v14m8-14v14',
    prev:'M5 5v14M19 5 8 12l11 7Z',next:'M19 5v14M5 5l11 7-11 7Z',
    mute:'M3 9h4l5-4v14l-5-4H3ZM16 9l6 6m0-6-6 6',
    sound:'M3 9h4l5-4v14l-5-4H3ZM16 8a6 6 0 0 1 0 8m3-11a10 10 0 0 1 0 14',
    full:'M8 3H3v5m13-5h5v5M3 16v5h5m13-5v5h-5',
    link:'M9 15l6-6m-5 9-1 1a5 5 0 0 1-7-7l5-5a5 5 0 0 1 6-1m1 0 1-1a5 5 0 0 1 7 7l-5 5a5 5 0 0 1-6 1',
    note:'M5 20V5q0-2 2-2h10q2 0 2 2v15l-7-4Z',
    book:'M12 6Q8 3 2 5v14q6-2 10 1 4-3 10-1V5q-6-2-10 1v14',
    down:'M6 9l6 6 6-6',up:'M6 15l6-6 6 6',close:'M5 5l14 14M19 5 5 19',
    region:'M3 8V3h5m8 0h5v5M3 16v5h5m13-5v5h-5M8 8h8v8H8Z',
    list:'M4 6h1m4 0h11M4 12h1m4 0h11M4 18h1m4 0h11',
    jump:'M4 6v6h12M11 7l5 5-5 5M20 5v14',
    external:'M9 5H4v15h15v-5M12 12 21 3m-7 0h7v7'
  };
  let view=null;
  function el(parent,tag='div',cls='',text){
    const n=document.createElement(tag);
    if(cls)n.className=cls;
    if(text!=null)n.textContent=text;
    if(parent)parent.appendChild(n);
    return n;
  }
  function svg(p,name){
    const icon=document.createElementNS('http://www.w3.org/2000/svg','svg');
    icon.setAttribute('viewBox','0 0 24 24');icon.setAttribute('aria-hidden','true');
    const path=document.createElementNS(icon.namespaceURI,'path');
    path.setAttribute('d',icons[name]);icon.appendChild(path);p.appendChild(icon);
  }
  function button(p,text,run,cls='',icon=''){
    const b=el(p,'button','cp-btn '+cls);
    b.type='button';
    if(icon)svg(b,icon);
    if(text)el(b,'span','',text);
    b.onclick=run;
    return b;
  }
  function ib(p,name,title,fn,cls=''){
    const b=button(p,null,fn,cls+' cp-icon',name);b.title=title;b.setAttribute('aria-label',title);return b;
  }
  function option(p,label,value){const o=el(p,'option','',label);o.value=value}
  function range(p,name,cls=''){
    const n=el(p,'input','cp-slider '+cls);n.type='range';n.min=0;n.max=100;n.step=.01;n.setAttribute('aria-label',name);return n;
  }
  const playable=v=>v?.type==='video'||v?.type==='audio';
  const visible=v=>v?.type==='video'||v?.type==='image';
  const side=i=>i?'B':'A';
  const readable=m=>m?.label||'未命名版本';
  function close(){
    if(!view)return;
    const v=view;view=null;
    v.stop();
    host.hidden=true;host.replaceChildren();
  }
  function open(project,versions,indexA=0,indexB=-1,startTime,initialMark){
    const prefs=typeof canvasSettings==='undefined'?{}:canvasSettings.current;
    close();
    if(!Array.isArray(versions)||!versions.length){ctx.notify('这个项目尚无可预览的成果。');return}
    host.hidden=false;
    host.replaceChildren();
    const root=el(host,'section','vc-cmp');root.tabIndex=-1;
    const picks=[versions[indexA]?indexA:0,versions[indexB]?indexB:-1];
    if(picks[0]===picks[1])picks[1]=-1;
    let sides=[],mode=picks[1]>=0?'pair':'solo',synced=true,lead=0,voice=prefs.muted?-1:0,speed=prefs.speed||1,offset=0,mix=50;
    let raf=0,pending=false,marks=[],draw=-1,pin=null,timelineStop=()=>{},draft='',trackKey='',zoomLevel=100;
    let readGeneration=0,drawerBody=null,listing=false,marksButton=null,pinLayer=null,reader=null;
    const cache=new WeakMap();
    const controller=new AbortController();
    const listen=(node,event,handler,capture=false)=>node.addEventListener(event,handler,{signal:controller.signal,capture});
    const item=i=>versions[picks[i]];
    const media=i=>sides[i]?.media;
    const duration=i=>Number.isFinite(media(i)?.duration)&&media(i).duration>0?media(i).duration:Math.max(0,Number(item(i)?.duration)||0);
    const time=i=>{
      const s=sides[i],m=media(i);
      if(!m?.readyState)return s?.start||0;
      return m.paused&&Number.isFinite(s.target)&&Math.abs(m.currentTime-s.target)<.000002?s.start:m.currentTime
    };
    const hasPair=()=>picks[1]>=0;
    const twoClocks=()=>hasPair()&&playable(item(0))&&playable(item(1));
    const overlaid=()=>hasPair()&&visible(item(0))&&visible(item(1));
    const audible=i=>playable(item(i))&&item(i).hasAudio!==false;
    const transport=()=>mode==='solo'||playable(item(lead))?lead:(playable(item(1-lead))?1-lead:lead);
    const now=()=>time(transport());
    const alive=()=>view?.root===root;
    const savedFocus=document.activeElement;
    const warn=message=>{if(alive())ctx.notify(String(message))};
    const heading=el(root,'div','cp-heading');
    const tools=el(heading,'div','cp-tools');
    const viewport=el(root,'div','cp-viewport');
    const labels=el(viewport,'div','cp-labels');
    const stage=el(viewport,'div','cp-stage');
    const control=el(root,'div','cp-transport');
    const track=el(root,'div','cp-track');
    const foot=el(root,'div','cp-foot');
    const shade=el(root,'div','cp-shade');shade.hidden=true;
    const comments=el(root,'section','cp-drawer');comments.hidden=true;
    comments.setAttribute('aria-label','项目批注');
    const hand=el(root,'div','cp-hand');hand.hidden=true;
    const setHand=msg=>{hand.textContent=msg;hand.hidden=!msg};
    const dismiss=()=>{drawerBody=null;listing=false;comments.hidden=shade.hidden=true;draw=-1;root.classList.remove('cp-drawing');setHand('');root.focus({preventScroll:true})};
    let editing=null,saving=false;
    function preserve(next){
      if(saving){warn('正在保存批注，请稍候。');return}
      if(!editing||!draft.trim()&&!editing.region){editing=null;draft='';return next()}
      if(draw>=0)editor(editing.i,editing.region);
      drawerBody.querySelector('.cp-draft-guard')?.remove();
      const box=el(drawerBody,'section','cp-draft-guard');
      box.setAttribute('role','alert');
      el(box,'strong','','这条批注还没有保存');
      const row=el(box,'div','cp-row');
      const keep=button(row,'继续编辑',()=>{box.remove();editing?.field?.focus()});
      button(row,'放弃本次填写',()=>{editing=null;draft='';next()},'cp-plain');
      keep.focus();
    }
    const requestClose=()=>preserve(()=>{pin=null;sides.forEach((s,i)=>drawPin(i));dismiss()});
    shade.onclick=requestClose;
    function shutdown(){
      controller.abort(); clean();root.remove();
      if(document.fullscreenElement===root)document.exitFullscreen().catch(()=>{});
      if(savedFocus?.isConnected)savedFocus.focus({preventScroll:true});
    }
    view={root,stop:shutdown};
    function goBack(){
      if(editing||saving)return preserve(goBack);
      const positions=[];
      for(const [i,s] of sides.entries()){
        if(!s.media?.readyState||s.failed||!s.gap.hidden)continue;
        const v=item(i);
        positions.push({mediaId:v.id,nodeId:v.nodeId,fingerprint:v.fingerprint,time:time(i)})
      }
      const result={indexA:picks[0],indexB:picks[1],time:time(lead),mediaId:item(lead)?.id,positions};
      close();ctx.back(result);
    }
    function clean(){
      reader?.dispose();reader=null;
      halt();timelineStop();timelineStop=()=>{};trackKey='';
      for(const s of sides){
        if(s?.media){
          s.media.onloadedmetadata=s.media.onerror=s.media.onended=s.media.onpause=s.media.onplay=s.media.onwaiting=s.media.onseeked=null;
          s.media.removeAttribute('src');s.media.load();
        }
        s?.resize?.disconnect();
      }
      sides=[];raf=0;pending=false;
    }
    function audioRouting(){
      // 先关两路再打开一路，切换期间不会有双音轨重叠。
      for(const s of sides)if(s.media)s.media.muted=true;
      for(const [i,s] of sides.entries())if(s.audio){
        const on=i===voice&&audible(i)&&!s.failed;
        if(s.media)s.media.muted=!on;
        s.audio.setAttribute('aria-pressed',String(on));s.audio.replaceChildren();
        svg(s.audio,on?'sound':'mute');el(s.audio,'span','',audible(i)?on?'音频开启':'静音':'无音轨');
        s.audio.disabled=!audible(i)||s.failed;
      }
    }
    function halt(){
      cancelAnimationFrame(raf);raf=0;
      for(const s of sides)s.media?.pause();
      playBadge();
    }
    function playBadge(){
      const btn=control.querySelector('[data-play]');if(!btn)return;
      const running=media(transport())&&!media(transport()).paused;
      if(btn.dataset.running===String(!!running))return;
      btn.dataset.running=String(!!running);btn.replaceChildren();svg(btn,running?'pause':'play');
      btn.title=running?'暂停 · 空格':'播放 · 空格';btn.setAttribute('aria-label',btn.title);
    }
    function setTime(i,t){
      const s=sides[i];if(!s?.media||s.failed)return;
      const at=duration(i)>0?clamp(t,0,duration(i)):Math.max(0,t);
      s.start=at;
      s.target=comparisonTools.decodeAt(item(i),at,duration(i));
      if(s.media.readyState>0&&Math.abs(s.media.currentTime-s.target)>.000001)s.media.currentTime=s.target;
    }
    function follow(immediate=false){
      if(!twoClocks()||!synced)return;
      const i=transport(),j=1-i,master=media(i),follower=media(j);
      if(!master||!follower||sides[j].failed||!duration(j))return;
      const target=paired(i,time(i),offset,duration(j));
      const outside=target.outside;
      sides[j].gap.hidden=!outside;
      if(immediate||Math.abs(time(j)-target.t)>(master.paused ? .001 : .043)){
        if(immediate||!follower.seeking)setTime(j,target.t);
      }
      if(master.paused||outside||target.t>=duration(j))follower.pause();
      else if(follower.paused&&!pending&&follower.readyState>=1){
        pending=true;
        follower.play().catch(()=>{if(alive()&&follower===media(j)&&!master.paused){halt();warn('另一版无法同步播放，请检查解码器或关闭同步。')}}).finally(()=>{pending=false});
      }
    }
    function tick(){
      if(!alive())return;
      const m=media(transport());follow();update();
      if(m&&!m.paused)raf=requestAnimationFrame(tick);
    }
    function seek(t){
      pin=null;sides.forEach((s,i)=>drawPin(i));setTime(transport(),t);follow(true);update();
    }
    function play(){
      const i=transport(),m=media(i);
      if(!m||sides[i].failed)return;
      if(!m.paused){halt();return}
      pin=null;sides.forEach((s,j)=>drawPin(j));
      if(m.ended||time(i)>=duration(i))seek(0);
      m.play().catch(()=>{if(alive()&&m===media(i)){halt();warn('无法播放这份媒体，请检查格式或原件。')}});
    }
    function advance(d){
      halt();const i=transport();seek(step(item(i),time(i),d,duration(i)));
    }
    function dual(what){
      halt();synced=what;
      if(synced)follow(true);else for(const s of sides)s.gap.hidden=true;
      layout();update();
    }
    function focus(i){
      if(!sides[i]||i===lead)return;
      const running=media(transport())&&!media(transport()).paused;
      halt();lead=i;pin=null;sides.forEach((s,n)=>drawPin(n));
      if(audible(i)&&voice!==-1)voice=i;
      layout();update();
      if(running&&synced&&media(lead))play();
    }
    function select(i,n){
      if(n===picks[i])return;
      const a=time(0),b=time(1);
      if(i===1&&n===picks[0]&&!hasPair())return;
      const swapping=n===picks[1-i]&&n>=0;
      if(swapping){
        picks[1-i]=picks[i];picks[i]=n;
        if(mode!=='solo')lead=1-lead;
        if(voice>=0)voice=1-voice;
      }else picks[i]=n;
      if(picks[1]<0){lead=0;mode='solo'}
      else if(i===1&&mode==='solo')mode='pair';
      if(!overlaid()&&mode!=='solo')mode='pair';
      if(!audible(voice)&&voice!==-1)voice=audible(0)?0:1;
      offset=swapping?-offset:0;pin=null;zoomLevel=100;stage.style.setProperty('--cp-scale','1');
      if(swapping)build(b,a);else build(a,synced?a:b);
    }


    function buildHeader(){
      heading.replaceChildren();
      button(heading,'返回画布',goBack,'cp-plain cp-back','back');
      el(heading,'span','cp-rule');
      const title=el(heading,'strong','cp-title',project.name+(hasPair()?' · 双版对比':' · 成果预览'));title.title=title.textContent;
      if(project.status)el(heading,'span','cp-tag',project.status);
      heading.appendChild(tools);tools.replaceChildren();
      if(!hasPair()&&versions.length>1){
        button(tools,'添加对比',()=>select(1,versions.findIndex((x,i)=>i!==picks[0])),'','jump');
      }
      const strip=hasPair()?el(tools,'div','cp-strip'):null;
      for(const [k,label] of [['pair','并排'],['fade','叠化'],['split','分割线'],['solo','单画面']]){
        if(!hasPair()||reader&&(k==='fade'||k==='split'))continue;
        const b=button(strip,label,()=>{mode=k;layout();update()});
        b.setAttribute('aria-pressed',String(k===mode));
        if((k==='fade'||k==='split')&&!overlaid()){
          b.disabled=true;b.title='两边均为图像或视频时可用';
        }
      }
      if(mode==='solo'&&hasPair())button(tools,'切换 '+side(1-lead),()=>focus(1-lead),'cp-plain');
      const full=ib(tools,'full',document.fullscreenElement?'退出全屏':'全屏',async()=>{
        try{
          if(document.fullscreenElement)await document.exitFullscreen();else await root.requestFullscreen()
        }catch{
          root.classList.toggle('cp-theatre');warn('系统未开启全屏权限，已切换到专注视图。')
        }
      },'cp-plain');
      full.setAttribute('aria-pressed',String(document.fullscreenElement===root));
    }
    function makeLabel(i){
      const s=sides[i],v=item(i);
      const row=el(labels,'div','cp-label');
      const badge=button(row,side(i),()=>focus(i),'cp-id');
      badge.title='以 '+side(i)+' 为基准画面';badge.setAttribute('aria-pressed',String(i===lead));
      const pick=el(row,'select','cp-pick');pick.setAttribute('aria-label',side(i)+' 版来源');
      versions.forEach((m,j)=>option(pick,readable(m),j));
      if(i===1)option(pick,'取消对比',-1);
      pick.value=String(picks[i]);pick.title=readable(v);pick.onchange=()=>select(i,Number(pick.value));
      if(v.type==='text'){
        if(v.truncated)el(row,'span','cp-excerpt','仅开头').title='达到 128 KiB 预览上限，末行可能不完整。';
        else if(reader)el(row,'span','cp-muted cp-length',reader.length(i)+' 行')
      }
      if(playable(v)){
        if(!synced&&twoClocks()){
          const stamp=button(row,'',()=>focus(i),'cp-stamp');stamp.title='切换播放控制到 '+side(i);s.counter=stamp;
        }
        s.audio=button(row,'',()=>{
          const muted=voice===i;focus(i);voice=muted?-1:i;audioRouting()
        },'cp-audio cp-plain');
        s.audio.title=audible(i)?'只播放 '+side(i)+' 的声音，重复点击静音':'这份文件没有音轨';
      }else s.audio=null;
      if(typeof ctx.reveal==='function')ib(row,'external','查看此版原件',()=>showSource(i),'cp-plain cp-source');
    }
    async function showSource(i){
      try{await ctx.reveal(item(i))}catch(e){warn(e)}
    }
    function unsupported(s,i,msg){
      if(!alive()||s!==sides[i])return;
      s.failed=true;s.main.hidden=true;s.gap.hidden=true;
      const tag=el(s.panel,'div','cp-fallback');
      el(tag,'strong','',msg);el(tag,'span','',readable(item(i)));
      if(ctx.reveal)button(tag,'查看原件',()=>showSource(i),'','external');
      if(i===transport()){halt();if(sides[1-i]&&!sides[1-i].failed&&playable(item(1-i)))lead=1-i}
      layout();
    }
    function pane(i,start){
      const v=item(i);
      const panel=el(stage,'div','cp-panel cp-'+v.type);
      const main=el(panel,'div','cp-main');
      const gap=el(panel,'span','cp-gap','当前时刻没有对应画面');gap.hidden=true;
      const overlay=el(panel,'div','cp-region');overlay.hidden=true;
      const s=sides[i]={panel,main,gap,overlay,start,failed:false};
      if(v.type==='text'&&typeof v.text==='string'){
        s.lines=el(main,'div','cp-lines');
      }else if(typeof v.url==='string'&&/^(blob:|data:(?:image|audio|video)\/|(?:\.?\/)?[\w-]+\/|asset:\/\/|https?:\/\/(?:asset|tauri|canvas-stream)\.localhost\/)/i.test(v.url)&&(playable(v)||visible(v))){
        let file;
        if(v.type==='image'){
          file=el(main,'img','cp-media');
          file.alt=readable(v);file.draggable=false;
          file.onload=()=>drawPin(i);
        }else{
          if(v.type==='audio'){
            const splash=el(main,'div','cp-audio-splash');
            svg(splash,'sound');el(splash,'strong','',readable(v));
          }
          file=el(main,v.type,'cp-media');
          if(v.stream)file.crossOrigin='anonymous';
          file.playsInline=true;file.preload='auto';file.muted=true;
          s.media=file;file.defaultPlaybackRate=file.playbackRate=speed;
          file.onplay=()=>{if(i!==transport())return;cancelAnimationFrame(raf);tick()};
          file.onended=()=>{if(i===transport()){halt();update()}};
          file.onpause=()=>{if(i===transport()&&s===sides[i]){follow();playBadge()}};
          file.onseeked=()=>{if(i===transport()&&s===sides[i]&&file.paused)update()};
          file.onloadedmetadata=()=>{
            if(s!==sides[i]||!alive())return;
            file.playbackRate=speed;
            setTime(i,s.start);follow(true);update();drawPin(i);
            if(s===sides[transport()])loadTrack();
          };
          file.onclick=()=>{if(draw===-1){if(!synced)focus(i);play()}};
          file.onwaiting=()=>{if(i===transport()&&synced)media(1-i)?.pause()};
        }
        s.file=file;
        file.onerror=()=>unsupported(s,i,'这份文件暂时无法解码');
        file.src=v.url;
      }else queueMicrotask(()=>unsupported(s,i,'暂无可用预览'));
      s.resize=new ResizeObserver(()=>{if(s===sides[i])drawPin(i)});s.resize.observe(panel);
      panel.onpointerdown=e=>startRectangle(i,e);
    }
    function build(a,b){
      clean();
      stage.replaceChildren();
      pane(0,a);if(hasPair())pane(1,b);
      if(sides.every(s=>s.lines))reader=createTextReader({panes:sides.map(s=>s.lines),items:sides.map((s,i)=>item(i)),el,ib});
      if(!playable(item(lead))&&playable(item(1-lead)))lead=1-lead;
      if(voice!==-1&&!audible(voice))voice=audible(lead)?lead:audible(1-lead)?1-lead:-1;
      layout();update();
    }
    function layout(){
      buildHeader();
      root.dataset.mode=mode;root.dataset.lead=String(lead);
      labels.replaceChildren();
      for(const [i,s] of sides.entries()){
        s.counter=null;
        makeLabel(i);
        s.panel.hidden=mode==='solo'&&i!==lead;
        s.panel.classList.toggle('cp-active',i===lead);
        s.panel.classList.toggle('cp-layer',i===1&&mode!=='solo'&&mode!=='pair');
      }
      audioRouting();
      control.replaceChildren();stage.querySelector('.cp-split')?.remove();
      const left=el(control,'div','cp-left');
      const center=el(control,'div','cp-center');
      const right=el(control,'div','cp-right');
      if(mode==='split'||mode==='fade'){
        const box=mode==='fade'?left:stage;
        const line=range(box,mode==='fade'?'B 画面透明度':'画面分割位置',mode==='fade'?'cp-fader':'cp-split');
        if(mode==='fade'){labelControl(line,'叠化');}
        line.value=mix;
        line.oninput=()=>{mix=Number(line.value);paintMix()};
        paintMix();
      }
      if(twoClocks()||hasPair()&&item(0).type==='text'&&item(1).type==='text'){
        const b=button(left,twoClocks()?'同步播放':'同步滚动',()=>dual(!synced),'cp-sync','link');
        b.setAttribute('aria-pressed',String(synced));el(b,'i');
        if(twoClocks()){
          if(!synced)button(left,'设为对齐点',()=>{offset=time(1)-time(0);dual(true)},'cp-align');
          if(offset)button(left,(offset>0?'+':'')+offset.toFixed(2)+'s ×',()=>{offset=0;dual(true)},'cp-align').title='清除对齐偏移';
        }
      }
      for(const s of sides){s.slider?.remove();s.slider=null}
      if(!synced&&twoClocks()){
        for(const [i,s] of sides.entries()){
          const slider=range(s.panel,'独立定位 '+side(i),'cp-local');
          slider.oninput=()=>{if(i===lead)seek(duration(i)*Number(slider.value)/100);else {setTime(i,duration(i)*Number(slider.value)/100);update()}};
          s.slider=slider;
        }
      }
      const i=transport();
      if(media(i)&&!sides[i].failed){
        const timed=item(i).type==='video'&&(item(i).frameTimes?.length||item(i).fps);
        const unit=timed?'帧':' 0.1 秒';
        ib(center,'prev','上一'+unit+' · ←',()=>advance(-1),'cp-plain');
        ib(center,'play','播放 · 空格',play,'cp-play').dataset.play='1';
        ib(center,'next','下一'+unit+' · →',()=>advance(1),'cp-plain');
        const rate=el(center,'select','cp-rate');rate.setAttribute('aria-label','播放速度');
        for(const n of [.25,.5,.75,1,1.25,1.5,2])option(rate,(n===1?'1.0':n)+'×',n);
        rate.value=String(speed);
        rate.onchange=()=>{speed=Number(rate.value);for(const s of sides)if(s.media)s.media.playbackRate=speed};
        if(!synced&&twoClocks())button(right,'控制 '+side(i),()=>focus(1-i),'cp-switch');
        const jump=el(right,'input','cp-jump');jump.type='text';jump.maxLength=14;jump.autocomplete='off';
        jump.title='输入时码后按回车跳转';jump.setAttribute('aria-label','跳转到时码');
        jump.onfocus=()=>{halt();jump.select()};
        jump.onkeydown=e=>{
          if(e.key==='Enter'){
            const n=parseClock(jump.value);
            if(n==null||n>duration(transport())){warn('请输入片长内的时码，例如 00:03.250。');jump.select();return}
            jump.blur();seek(n);root.focus({preventScroll:true});
          }
          if(e.key==='Escape'){jump.blur();update()}
        };
        jump.onblur=()=>update();
        el(right,'span','cp-duration');
      }else{
        reader?.controls(center,right,synced,lead);
        if(sides.some((s,i)=>item(i).type==='image')){
          const fitButton=button(center,'适应窗口',()=>{zoom.value=100;zoom.oninput()},'cp-align');
          const zoom=range(center,'两侧同步缩放','cp-fader');zoom.min=50;zoom.max=300;zoom.step=5;zoom.value=zoomLevel;
          zoom.oninput=()=>{zoomLevel=Number(zoom.value);stage.style.setProperty('--cp-scale',zoomLevel/100);sides.forEach((s,j)=>drawPin(j))};
          fitButton.title='重置图片缩放';
        }
      }
      foot.replaceChildren();
      const caption=el(foot,'div','cp-caption');
      svg(caption,'book');el(caption,'strong','cp-chapter');
      el(caption,'span','cp-shot');el(caption,'span','cp-frame');
      const ops=el(foot,'div','cp-markers');
      marksButton=button(ops,'批注 '+marks.length,showMarks,'cp-plain cp-notes','list');
      button(ops,reader?'批注此稿':'标记此处',()=>startMark(lead),'cp-bookmark','note');
      loadTrack();update();
    }
    function labelControl(input,title){
      input.before(el(null,'span','cp-fade-title',title));
    }
    function paintMix(){stage.style.setProperty('--cp-mix',mix+'%');stage.style.setProperty('--cp-opacity',mix/100)}
    function currentShot(i=transport()){return shotAt(item(i),markTime(item(i),time(i),duration(i)))}
    function update(){
      const i=transport(),t=now(),d=duration(i),shot=currentShot(i),v=item(i);
      const set=(selector,value)=>{
        const n=root.querySelector(selector);if(n&&n.textContent!==value)n.textContent=value;
      };
      const jump=control.querySelector('.cp-jump');
      if(jump&&document.activeElement!==jump)jump.value=clock(t);
      set('.cp-duration',' / '+clock(d));
      set('.cp-chapter',shot?.chapter||shot?.title||readable(v));
      set('.cp-shot',shot?.id||shot?.shot||'');
      const index=frame(v,markTime(v,t,d),d);
      set('.cp-frame',v.type==='video'&&index!=null?'第 '+index+' 帧'+(v.vfr&&!v.frameTimes?.length?'（估算）':''):playable(v)?clock(t):'');
      track.style.setProperty('--cp-progress',clamp(t/d)*100+'%');
      const n=track.querySelector('.cp-scrub');
      if(n){n.value=clamp(t/d)*100;n.setAttribute('aria-valuetext',clock(t))}
      for(const [j,s] of sides.entries()){
        if(s.counter)s.counter.textContent=clock(time(j));
        if(s.slider)s.slider.value=clamp(time(j)/duration(j))*100;
      }
      playBadge();
    }


    // 缩略图和波形只从当前样本读取。离开页面时中止解码并释放所有临时播放器。
    function loadTrack(){
      const i=transport(),v=item(i),durationSec=duration(i);
      const versionKey=JSON.stringify([i,picks[i],durationSec,!!media(i)?.readyState,sides[i].failed]);
      if(trackKey===versionKey)return;
      trackKey=versionKey;timelineStop();track.replaceChildren();pinLayer=null;
      track.hidden=!media(i)||sides[i].failed;
      if(track.hidden)return;
      const ruler=el(track,'div','cp-ruler');
      for(let n=0;n<=8;n++){
        const t=durationSec*n/8;
        el(ruler,'span','',durationSec<8?clock(t).slice(3,7):clock(t).split('.')[0]);
      }
      const grid=el(track,'div','cp-grid');
      const canvas=el(grid,'canvas','cp-film');
      const wave=el(grid,'canvas','cp-wave');
      const info=el(grid,'span','cp-wave-info');
      const scrub=range(grid,'定位播放时间','cp-scrub');scrub.step=.001;
      scrub.oninput=()=>seek(duration(i)*Number(scrub.value)/100);
      el(grid,'i','cp-cursor');
      pinLayer=el(grid,'div','cp-pin-layer');paintPins();
      const audioOnly=v.type==='audio';
      canvas.hidden=audioOnly;
      let cancelled=false,decoder,probe;
      const ctrl=new AbortController();
      timelineStop=()=>{
        cancelled=true;ctrl.abort();
        if(probe){probe.onseeked=probe.onloadedmetadata=null;probe.removeAttribute('src');probe.load();probe=null}
        if(decoder?.close&&decoder.state!=='closed')decoder.close().catch(()=>{});
      };
      if(!durationSec||!media(i).readyState)return;
      const width=Math.max(600,Math.floor(grid.clientWidth)||600);
      if(!cache.has(v))cache.set(v,{});
      const loaded=cache.get(v);
      if(loaded.film){
        canvas.width=loaded.film.width;canvas.height=loaded.film.height;
        canvas.getContext('2d').drawImage(loaded.film,0,0);
      }else if(v.type==='video'){
        const ctx2=canvas.getContext('2d');
        const count=clamp(Math.floor(width/124),7,15);
        canvas.width=count*200;canvas.height=112;
        let n=0;
        probe=document.createElement('video');probe.preload='metadata';probe.muted=true;probe.playsInline=true;
        if(v.stream)probe.crossOrigin='anonymous';
        const seekThumb=()=>{if(!cancelled)probe.currentTime=durationSec*(n+.5)/count};
        probe.onloadedmetadata=seekThumb;
        probe.onseeked=()=>{
          if(cancelled||!probe)return;
          try{ctx2.drawImage(probe,200*n,0,198,112)}catch{return}
          if(++n<count)seekThumb();
          else {loaded.film=canvas;probe.onseeked=probe.onloadedmetadata=null;probe.removeAttribute('src');probe.load();probe=null}
        };
        probe.src=v.url;
      }
      async function decode(){
        if(!audioOnly&&prefs.waveform===false){wave.hidden=true;info.textContent='';return}
        if(!audible(i)){info.textContent='无音轨';return}
        if(v.stream){info.textContent='按需播放，不预读整条音轨';return}
        wave.width=width*2;wave.height=audioOnly?144:74;
        let data=v.waveform||loaded.peaks;
        if(!data?.length){
          if(durationSec>480){info.textContent='长片未提供波形索引';return}
          const response=await fetch(v.url,{signal:ctrl.signal});
          if(!response.ok||Number(response.headers.get('content-length'))>33554432)throw Error();
          const encoded=await response.arrayBuffer();
          if(cancelled||encoded.byteLength>33554432)throw Error();
          decoder=new OfflineAudioContext(1,1,12000);
          const buffer=await decoder.decodeAudioData(encoded);
          if(cancelled)return;
          data=loaded.peaks=peaks(buffer.getChannelData(0),width);
        }
        const g=wave.getContext('2d');
        const base=wave.height/2,dx=wave.width/data.length;
        g.fillStyle='#aa9e92';
        let max=.0001;
        for(const n of data)max=Math.max(max,n);
        for(let n=0;n<data.length;n++){
          const a=Math.max(.9,base*clamp(data[n]/max)*.92);
          g.fillRect(n*dx,base-a,Math.max(dx*.9,1),a*2);
        }
      }
      decode().catch(()=>{if(!cancelled)info.textContent='波形不可用'});
    }
    function bounds(s){
      const {file,main}=s;
      if(!file)return null;
      const b=file.getBoundingClientRect(),rect=main.parentElement.getBoundingClientRect();
      const area=fit(b.width,b.height,file.videoWidth||file.naturalWidth,file.videoHeight||file.naturalHeight);
      return {...area,left:b.left+area.x,top:b.top+area.y,ox:b.left+area.x-rect.left,oy:b.top+area.y-rect.top};
    }
    function drawPin(i){
      const s=sides[i];if(!s)return;
      const r=pin?.index===i?pin.region:null,b=bounds(s);
      s.overlay.hidden=!r||!b;
      if(r&&b)Object.assign(s.overlay.style,{left:b.ox+r.x*b.w+'px',top:b.oy+r.y*b.h+'px',width:r.w*b.w+'px',height:r.h*b.h+'px'});
    }
    function startRectangle(i,e){
      if(draw<0||e.button!==0)return;
      const s=sides[i],target=mode==='pair'?i:draw;
      const b=bounds(sides[target]);if(!b?.w||!b?.h)return;
      const pos=p=>[(p.clientX-b.left)/b.w,(p.clientY-b.top)/b.h];
      const a=pos(e);if(a.some(n=>n<0||n>1))return;
      e.preventDefault();
      s.panel.setPointerCapture(e.pointerId);
      const move=p=>{pin={index:target,region:rect(a,pos(p))};drawPin(target)};
      s.panel.onpointermove=move;
      const clear=()=>{s.panel.onpointermove=s.panel.onpointerup=s.panel.onpointercancel=null};
      s.panel.onpointerup=p=>{
        if(draw<0){clear();return}
        move(p);clear();
        if(pin.region.w*b.w<6||pin.region.h*b.h<6){
          pin=null;drawPin(target);setHand('框选范围过小，请重新拖动 · Esc 取消');return;
        }
        const region=pin.region;
        editor(target,region);
      };
      s.panel.onpointercancel=()=>{clear();pin=null;drawPin(target);if(editing)editor(editing.i,editing.region);else dismiss()};
    }
    function drawer(title){
      dismiss();shade.hidden=comments.hidden=false;
      comments.replaceChildren();const head=el(comments,'div','cp-drawer-title');
      el(head,'strong','',title);ib(head,'close','关闭批注',requestClose,'cp-plain');
      drawerBody=el(comments,'div','cp-scroll');
      return drawerBody;
    }
    function startMark(i){
      if(editing||saving)return preserve(()=>startMark(i));
      halt();draft='';editor(i,null);
    }
    function editor(i,region){
      if(saving)return;
      const v=item(i);
      const t=markTime(v,time(i),duration(i));
      const shot=shotAt(v,t);
      const box=drawer(v.type==='text'?'批注此稿':'标记此处');
      const tabs=el(box,'div','cp-strip');
      for(const [n] of sides.entries()){
        const b=button(tabs,side(n)+' · '+readable(item(n)),()=>editor(n,null));
        b.setAttribute('aria-pressed',String(n===i));
      }
      const position=[playable(v)?clock(t):'',shot?.id||shot?.shot].filter(Boolean).join(' · ');
      if(v.type==='text')el(box,'p','cp-muted','批注关联这份文稿。若针对特定段落，请在意见中写明行号。');
      else if(position)el(box,'p','cp-muted',position);
      pin=region?{index:i,region}:null;sides.forEach((s,n)=>drawPin(n));
      if(visible(v)&&!sides[i].failed){
        button(box,region?'重新框选':'框选画面区域',()=>{
          dismiss();
          if(mode!=='pair') {mode='solo';focus(i);layout()}
          draw=i;root.classList.add('cp-drawing');setHand('在画面中拖动框选 · Esc 取消');
        },'','region');
        if(region)el(box,'p','cp-muted','已选中画面区域');
      }
      const label=el(box,'label','cp-note-field','修改意见');
      const note=el(label,'textarea','');note.maxLength=400;note.rows=5;note.placeholder='写下需要核查的细节…';
      editing={i,region,field:note};
      note.value=draft;note.oninput=()=>{draft=note.value;box.querySelector('.cp-draft-guard')?.remove()};
      const actions=el(box,'div','cp-row');
      button(actions,'取消',requestClose,'cp-plain');
      const confirm=button(actions,'保存批注',async()=>{
        const text=note.value.trim().replace(/[\r\n\t]+/g,' ');if(!text){note.focus();return}
        if(saving)return;
        box.querySelector('.cp-draft-guard')?.remove();
        saving=note.disabled=confirm.disabled=true;
        const mark={mediaId:v.id,nodeId:v.nodeId,time:t,frame:v.type==='video'?frame(v,t):null,shot:shot?.id||shot?.shot||'',
          shotTime:shot?.time??shot?.start??t,fingerprint:v.fingerprint||'',note:text,state:'open'};
        if(region)mark.region=region;
        try{
          const saved=await ctx.putMark(project.id,mark);
          if(!alive())return;
          applySaved(saved);
          if(box===drawerBody){draft='';editing=null;showMarks()}
        }catch(e){warn(e)}
        finally{saving=note.disabled=confirm.disabled=false}
      },'cp-primary');
      note.focus();
    }
    function jumpTo(m,i){
      halt();
      const mapped=mapMark(m,item(i));
      if(!mapped){warn('无法唯一对应此镜头，请手动核对。');return}
      dismiss();focus(i);seek(mapped.time);pin=m.region?{index:i,region:m.region}:null;
      if(mode==='split'||mode==='fade'){mode='solo';layout()}
      sides.forEach((s,n)=>drawPin(n));
      if(!mapped.original)warn('按镜号定位到对应片段，位置需人工复核。');
    }
    // 只更新批注层，绝不重建解码器、时码输入框、画面编辑器或尚未完成的框选。
    function paintPins(){
      if(!pinLayer)return;
      const i=transport(),v=item(i),d=duration(i);
      pinLayer.replaceChildren();
      for(const m of marks){
        if(m.mediaId!==v.id||mapMark(m,v)?.original!==true)continue;
        const marker=button(pinLayer,'',()=>jumpTo(m,i),'cp-pin');
        marker.title=clock(m.time)+' · '+m.note;marker.setAttribute('aria-label',marker.title);
        marker.style.left=clamp(m.time/d)*100+'%';marker.dataset.state=m.state;
      }
    }
    function repaintMarks(){
      if(marksButton){marksButton.replaceChildren();svg(marksButton,'list');el(marksButton,'span','','批注 '+marks.length)}
      paintPins();
      if(listing){
        const pos=drawerBody?.scrollTop||0;
        renderMarks();drawerBody.scrollTop=pos;
      }
    }
    function applySaved(saved){
      ++readGeneration;
      const all=new Map(marks.map(m=>[m.id,m]));
      all.set(saved.id,saved);marks=[...all.values()];
      repaintMarks();
    }
    async function refreshMarks(){
      const generation=++readGeneration;
      try{
        const rows=await ctx.getMarks(project.id);
        if(!alive()||generation!==readGeneration)return;
        const next=[...new Map(rows.map(m=>[m.id,m])).values()];
        if(JSON.stringify(next)===JSON.stringify(marks))return;
        marks=next;repaintMarks();
      }catch(e){if(alive()&&generation===readGeneration)warn(e)}
    }
    function showMarks(){
      renderMarks();
      return refreshMarks();
    }
    function renderMarks(){
      const box=drawer('项目批注 · '+marks.length);
      listing=true;
      const row=el(box,'div','cp-row');
      button(row,'新建批注',()=>startMark(lead),'','note');
      const exp=button(row,'导出返修清单',async()=>{
        exp.disabled=true;
        try{
          const out=await ctx.exportMarks(project.id);
          if(alive())el(box,'p','cp-export','已导出到 '+out);
        }catch(e){warn(e)}finally{exp.disabled=false}
      },'cp-primary');
      exp.disabled=!marks.length;
      if(!marks.length)el(box,'p','cp-muted','这个项目还没有批注。');
      const nodes=new Map((project.versions||[]).map(n=>[n.id,n]));
      for(const m of [...marks].sort((a,b)=>a.time-b.time)){
        const article=el(box,'article','cp-mark');
        const original=versions.findIndex(v=>v.id===m.mediaId&&(!m.nodeId||v.nodeId===m.nodeId)&&
          (!m.fingerprint||m.fingerprint===v.fingerprint));
        const version=versions[original];
        const node=nodes.get(m.nodeId);
        const file=node?.files?.find(f=>f.path===m.mediaId);
        const elsewhere=file&&ctx.locateOriginal&&(!version||!picks.includes(original));
        const top=el(article,'div','cp-row');
        const name=version?readable(version):file?.name||m.mediaId?.split(/[\\/]/).at(-1)||'原版本未找到';
        el(top,'strong','',name).title=file?.path||name;
        el(top,'span',m.state==='resolved'?'cp-ok':'cp-tag',m.state==='resolved'?'已处理':'待处理');
        const timed=playable(version)||m.frame!=null||!!m.shot||/\.(mp4|webm|mp3|wav|ogg)$/i.test(m.mediaId);
        const whole=(version?.type||node?.previewType)==='text';
        el(article,'p','cp-muted',[m.source==='suggestion'?'工具建议':'个人批注',timed?clock(m.time):whole?'整份文稿':'',m.shot,m.frame==null?'':'第 '+m.frame+' 帧',m.region?'区域批注':''].filter(Boolean).join(' · '));
        el(article,'div','cp-note-text',m.note);
        const actions=el(article,'div','cp-row');
        const jump=button(actions,elsewhere?(file.missing?'原件离线':'打开原版'):version?'回跳':'原版本未找到',()=>{
          if(!alive()||editing||saving)return;
          if(elsewhere){
            if(file.missing)return;
            goBack();return ctx.locateOriginal(project.id,m)
          }
          if(!version)return;
          const current=picks.indexOf(original);
          if(current<0)select(lead,original);
          jumpTo(m,current<0?lead:current);
        },'','jump');
        jump.disabled=elsewhere?!!file.missing:!version;
        if(elsewhere)jump.title=file.missing?'请先重新连接原目录':'离开当前对比，核对原件后打开这条批注';
        if(m.shot&&m.mediaId!==item(lead).id){
          button(actions,'对照当前镜头',()=>jumpTo(m,lead),'cp-plain');
        }
        const toggle=button(actions,m.state==='resolved'?'重新打开':'标记已处理',async()=>{
          toggle.disabled=true;
          try{
            const saved=await ctx.putMark(project.id,{...m,state:m.state==='resolved'?'open':'resolved'});
            if(!alive())return;
            applySaved(saved);
          }catch(e){warn(e)}finally{toggle.disabled=false}
        },'cp-plain');
      }
    }
    function key(e){
      if(!alive()||document.getElementById?.('preferences')?.open||e.isComposing||e.keyCode===229||e.defaultPrevented||e.altKey||e.ctrlKey||e.metaKey)return;
      if(e.key==='Escape'){
        if(document.fullscreenElement||e.target.classList?.contains('cp-jump'))return;
        if(root.classList.contains('cp-theatre')){root.classList.remove('cp-theatre');return}
        if(draw>=0&&editing){pin=null;editor(editing.i,editing.region)}
        else if(draw>=0||!comments.hidden)requestClose();
        else goBack();
      }else if(/INPUT|SELECT|TEXTAREA/.test(e.target.tagName)||!comments.hidden||draw>=0)return;
      else if(e.target.tagName==='BUTTON'&&e.key===' ')return;
      else if(reader&&e.key.toLowerCase()!=='m'){if(!reader.key(e))return}
      else if(e.key===' ')play();
      else if(e.key==='ArrowLeft'||e.key==='ArrowRight')advance(e.key==='ArrowLeft'?-1:1);
      else if(e.key.toLowerCase()==='m')startMark(lead);
      else return;
      e.preventDefault();e.stopImmediatePropagation();
    }
    listen(window,'keydown',key,true);
    if(prefs.blur)listen(window,'blur',halt);
    listen(document,'fullscreenchange',()=>{if(alive())buildHeader()});
    listen(document,'visibilitychange',()=>{if(document.hidden)halt();else refreshMarks()});
    listen(window,'focus',()=>{if(!document.hidden)refreshMarks()});
    const initial=Math.max(0,Number(startTime)||0);
    build(initial,initial);
    root.focus({preventScroll:true});
    if(initialMark){
      const j=picks.findIndex(idx=>versions[idx]?.id===initialMark.mediaId);
      if(j>=0)jumpTo(initialMark,j);
    }
    refreshMarks();
  }
  return {open,close};
}
