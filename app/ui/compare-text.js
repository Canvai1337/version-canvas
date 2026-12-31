'use strict';
// 行号从 0 起。缺行用 -1 留白，内容相同的两行始终在同一行展示。
function textAlignment(left,right){
  const split=text=>text.replace(/\r\n?/g,'\n').split('\n');
  const a=split(left),b=right==null?[]:split(right),rows=[],changes=[];
  const result={lines:[a,b],rows,changes,coarse:false};
  if(right==null){
    for(let i=0;i<a.length;i++)rows.push([i,-1]);
    return result
  }
  let x=0,y=0,budget=360000;
  function gap(i,j){
    if(x===i&&y===j)return;
    const at=rows.length;
    while(x<i||y<j)rows.push([x<i?x++:-1,y<j?y++:-1]);
    changes.push({at,end:rows.length})
  }
  function match(i,j){gap(i,j);rows.push([i,j]);x=i+1;y=j+1}
  // 小区间按最长公共子序列精确匹配，所有区间合计限制内存与工作量。
  function exact(l,r,u,v){
    const w=v-u+1,dp=new Uint32Array((r-l+1)*w);
    budget-=dp.length;
    for(let i=r-1;i>=l;i--)for(let j=v-1;j>=u;j--){
      const k=(i-l)*w+j-u;
      dp[k]=a[i]===b[j]?1+dp[k+w+1]:Math.max(dp[k+w],dp[k+1])
    }
    for(let i=l,j=u;i<r&&j<v;){
      const k=(i-l)*w+j-u;
      if(a[i]===b[j])match(i++,j++);
      else if(dp[k+w]>=dp[k+1])i++;
      else j++
    }
  }
  // 长稿先找双方只出现一次、相对顺序不变的行，将中间的改动拆成小段。
  function anchors(l,r,u,v){
    const unique=new Map();
    for(let i=l;i<r;i++)unique.set(a[i],unique.has(a[i])?-1:i);
    const pos=new Int32Array(r-l).fill(-1);
    for(let j=u;j<v;j++){
      const i=unique.get(b[j]);
      if(i>=0)pos[i-l]=pos[i-l]===-1?j:-2
    }
    const tails=[],parent=new Int32Array(r-l);
    for(let i=0;i<pos.length;i++){
      if(pos[i]<0)continue;
      let lo=0,hi=tails.length;
      while(lo<hi){
        const mid=(lo+hi)>>>1;
        if(pos[tails[mid]]<pos[i])lo=mid+1;else hi=mid
      }
      parent[i]=lo?tails[lo-1]:-1;
      tails[lo]=i
    }
    const found=[];
    for(let i=tails.at(-1);i>=0;i=parent[i])found.push([l+i,pos[i]]);
    return found.reverse()
  }
  function trace(l,r,u,v,depth){
    while(l<r&&u<v&&a[l]===b[u])match(l++,u++);
    let suffix=0;
    while(l<r&&u<v&&a[r-1]===b[v-1]){r--;v--;suffix++}
    if(l<r&&u<v){
      if((r-l+1)*(v-u+1)<=Math.min(200000,budget))exact(l,r,u,v);
      else{
        const points=depth<4?anchors(l,r,u,v):[];
        if(!points.length)result.coarse=true;
        else{
          for(const [i,j] of points){
            if(i>l&&j>u)trace(l,i,u,j,depth+1);
            match(i,j);l=i+1;u=j+1
          }
          if(l<r&&u<v)trace(l,r,u,v,depth+1)
        }
      }
    }
    while(suffix-->0)match(r++,v++)
  }
  trace(0,a.length,0,b.length,0);
  gap(a.length,b.length);
  return result
}

// 只有视口附近的行进入 DOM。每 64 行记一次实际高度，长行换行后两栏仍按同一位置滚动。
function createTextReader({panes,items,el,ib}){
  const {rows,lines,changes,coarse}=textAlignment(items[0].text,items[1]?.text);
  const block=64,unit=26,total=rows.length,count=Math.ceil(total/block);
  const marked=new Uint8Array(total);
  for(const {at,end} of changes)marked.fill(1,at,end);
  const views=panes.map((pre,i)=>({pre,i,paper:el(pre,'div','cp-paper'),from:-1,to:-1,last:0,visible:new Map(),
    start:new Float64Array(count+1),extra:new Float64Array(count)}));
  let together=true,source=0,active=-1,info=null;
  const prefix=items.some(v=>v.truncated);
  const allDifferent=items.length===2&&items.every(v=>v.fingerprint)&&items[0].fingerprint!==items[1].fingerprint;
  function offsets(v){
    v.start[0]=0;
    for(let i=0;i<count;i++)v.start[i+1]=v.start[i]+unit*Math.min(block,total-i*block)+v.extra[i]
  }
  function blockAt(v,top){
    let lo=0,hi=count;
    while(lo+1<hi){
      const mid=(lo+hi)>>>1;
      if(v.start[mid]<=top)lo=mid;else hi=mid
    }
    return lo
  }
  function mount(v,first,last){
    const {paper,i,visible}=v;
    for(const [n,pair] of visible)if(n<first||n>=last){pair.row.remove();visible.delete(n)}
    let next=null;
    for(let n=last-1;n>=first;n--){
      if(visible.has(n)){next=visible.get(n).row;continue}
      const idx=rows[n][i],empty=idx<0;
      const row=el(null,'div','cp-line'+(empty?' cp-space':marked[n]?' cp-change':''));
      if(empty)row.setAttribute('aria-hidden','true');
      el(row,'span','',empty?'':String(idx+1));
      const code=el(row,'code','',empty?' ':lines[i][idx]||' ');
      visible.set(n,{row,code});
      paper.insertBefore(row,next);next=row
    }
    v.from=first;v.to=last
  }
  function paint(targets,top,force=false,jump=-1,within=null){
    const v=targets[0],height=v.pre.clientHeight||520;
    const bottom=jump<0&&top>1&&v.pre.scrollHeight-height-top<2;
    const center=jump<0?blockAt(v,top):Math.floor(jump/block);
    const left=Math.max(0,center-1),right=Math.min(count,Math.max(center,blockAt(v,top+height))+2);
    const first=left*block,last=Math.min(total,right*block);
    const previous=v.start[center];
    if(force||targets.some(w=>w.from!==first||w.to!==last)){
      for(const w of targets)mount(w,first,last);
      const measured=[];
      // 读取和写入高度分开，避免每写一行都触发排版。
      for(let n=first;n<last;n++){
        let h=unit;
        for(const w of targets)h=Math.max(h,w.visible.get(n).code.offsetHeight||unit);
        measured.push(h)
      }
      for(const w of targets){
        w.extra.fill(0,left,right);
        for(let n=first;n<last;n++){
          const h=measured[n-first];
          w.extra[Math.floor(n/block)]+=h-unit;
          const row=w.visible.get(n).row;
          if(row._height!==h){row._height=h;row.style.minHeight=h+'px'}
        }
        offsets(w);
        w.paper.style.paddingTop=(12+w.start[left])+'px';
        w.paper.style.paddingBottom=(12+w.start[count]-w.start[right])+'px';
      }
    }
    top+=v.start[center]-previous;
    if(jump>=0){
      top=v.start[center]+12+(within==null?-height*.28:within*v.visible.get(jump).row._height);
      for(let n=center*block;n<jump;n++)top+=v.visible.get(n).row._height
    }
    if(bottom)top=v.start[count]+24-height;
    for(const w of targets){
      if(Math.abs(w.pre.scrollTop-top)>.4)w.pre.scrollTop=top;
      w.last=w.pre.clientHeight?w.pre.scrollTop:v.pre.scrollTop||0
    }
  }
  function targets(i){return together?[views[i],...views.filter(v=>v.i!==i)]:[views[i]]}
  function navigate(delta){
    if(!changes.length)return;
    active=active<0?(delta>0?0:changes.length-1):(active+delta+changes.length)%changes.length;
    const n=changes[active].at;
    for(const v of views)if(!together||v.i===source)paint(targets(v.i),v.start[Math.floor(n/block)],false,n);
    describe()
  }
  function describe(){
    if(!info)return;
    const location=(active<0?'':(active+1)+' / ')+changes.length+' 处差异';
    info.textContent=changes.length?(prefix?'开头 · ':'')+(coarse?'按段标示 · ':'')+location:
      prefix?(allDifferent?'开头一致，完整文件不同':'开头未见差异'):'未见文本差异';
    info.title=coarse?'长段重复或全部变化，无法逐行对齐的区域整段标色。':
      '左右留白表示该侧没有对应行。F7 跳到下一处，Shift+F7 跳到上一处。'
  }
  // 同一段长文在两栏和单栏可能相差数倍高度。重排时恢复行号与行内比例，不沿用像素位置。
  function anchor(v){
    if(v.from<0||v.last<=0)return null;
    let dy=v.last-v.start[Math.floor(v.from/block)]-12;
    for(let n=v.from;n<v.to;n++){
      const h=v.visible.get(n).row._height;
      if(dy<h||n===v.to-1)return {n,within:Math.min(1,dy/h)};
      dy-=h
    }
    return null
  }
  function redraw(){
    const saved=views.map(anchor);
    for(const v of views){v.extra.fill(0);offsets(v)}
    for(const v of views)if(!together||v.i===source){
      const at=saved[v.i];
      if(at)paint(targets(v.i),v.start[Math.floor(at.n/block)],true,at.n,at.within);
      else paint(targets(v.i),0,true)
    }
  }
  for(const v of views){
    const {pre,i}=v;
    pre.tabIndex=0;
    pre.setAttribute('aria-label',(i?'B':'A')+' 版文稿 · '+lines[i].length+' 行'+(items[i].truncated?'，仅显示开头':''));
    pre.style.setProperty('--cp-digits',String(Math.max(3,String(lines[i].length).length)+2)+'ch');
    pre.onscroll=()=>{
      if(!pre.clientHeight||Math.abs(v.last-pre.scrollTop)<.4)return;
      source=i;paint(targets(i),pre.scrollTop)
    }
  }
  const resize=new ResizeObserver(redraw);
  for(const {pre} of views)resize.observe(pre);
  return {
    length:i=>lines[i].length,
    dispose(){resize.disconnect();for(const {pre} of views)pre.onscroll=null},
    controls(center,right,sync,lead){
      together=sync&&views.length===2;
      if(views.length===2){
        if(changes.length)ib(center,'up','上一处差异 · Shift+F7',()=>navigate(-1),'cp-change-prev cp-plain');
        info=el(center,'span','cp-change-count');info.setAttribute('role','status');describe();
        if(changes.length)ib(center,'down','下一处差异 · F7',()=>navigate(1),'cp-change-next cp-plain')
      }
      if(prefix){
        const hint=el(right,'span','cp-limit','仅预览开头');
        hint.title='每份文稿最多预览前 128 KiB，末行可能不完整。可查看原文件。'
      }
      if(views[source]?.pre.closest?.('[hidden]'))source=lead;
      redraw()
    },
    key(e){
      if(e.key==='F7'&&changes.length){navigate(e.shiftKey?-1:1);return true}
      if(!['Home','End','PageUp','PageDown','ArrowUp','ArrowDown',' '].includes(e.key))return false;
      const current=views.find(v=>v.pre===e.target)||views[source],pre=current.pre;
      const step=Math.max(unit,pre.clientHeight-unit);
      pre.scrollTop=({Home:0,End:pre.scrollHeight,PageUp:pre.scrollTop-step,PageDown:pre.scrollTop+step,
        ArrowUp:pre.scrollTop-unit,ArrowDown:pre.scrollTop+unit,' ':pre.scrollTop+(e.shiftKey?-step:step)})[e.key];
      return true
    }
  }
}
