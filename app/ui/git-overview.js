'use strict';
// 极密历史使用独立的整图比例。保留每次提交和可见父边，不用同一天的聚合条推断位置。
const historyOverview=(()=>{
  function frame(graph,width,height,laneHeight){
    const margin=Math.min(44,Math.max(22,width*.055));
    const top=width<540?104:98,bottom=105;
    const rows=Math.max(0,graph.rows-1);
    const space=Math.max(1,height-top-bottom);
    const gap=Math.min(58,space/Math.max(rows,1));
    return {width,height,x:margin,y:top+(space-rows*gap)/2,
      k:Math.max(1,width-2*margin)/Math.max(graph.w,1),ky:gap/laneHeight}
  }
  function needed(graph,fit,width,height,vertical,laneHeight){
    return graph.nodes.length>0&&(
      fit.x+graph.w*fit.k>width-10||
      fit.y+Math.max(0,graph.rows-1)*laneHeight*vertical>height-62||
      graph.nodes.length>45&&fit.k<.16)
  }
  function nearest(graph,area,x,y){
    let best=null,closest=Infinity;
    for(const n of graph.nodes){
      const dx=area.x+n.x*area.k-x,dy=area.y+n.y*area.ky-y;
      const d=dx*dx+dy*dy;
      if(d<closest){best=n;closest=d}
    }
    return best
  }
  function trace(graph,area,n){
    const X=p=>area.x+p.x*area.k,Y=p=>area.y+p.y*area.ky;
    return n.p.map(hash=>{
      const from=graph.by.get(hash);if(!from||from.ch.hide)return '';
      const a=X(from),b=X(n),u=Y(from),v=Y(n);
      return 'M'+a+' '+u+'C'+(a+(b-a)*.36)+' '+u+' '+(b-(b-a)*.36)+' '+v+' '+b+' '+v
    }).join(' ')
  }
  const clamp=(n,lo,hi)=>Math.min(hi,Math.max(lo,n));
  function render(canvas,graph,area,colors,selected,dpr=1){
    const {width,height,k,ky,x,y}=area,d=clamp(dpr,1,2.5);
    canvas.width=Math.round(width*d);canvas.height=Math.round(height*d);
    canvas.style.width=width+'px';canvas.style.height=height+'px';
    const ctx=canvas.getContext('2d');
    ctx.scale(d,d);ctx.lineCap='round';ctx.lineJoin='round';
    const X=n=>x+n.x*k,Y=n=>y+n.y*ky;
    const color=n=>colors.lanes[n.ch.ci]||colors.accent;
    const dense=graph.rows>60||graph.nodes.length>width;
    const radius=clamp((width-2*x)/Math.max(1,graph.nodes.length)*.34,1.15,4);
    // 每条父边单独走向。高密度时降低支线透明度，优先看清主轴和节点。
    function edge(p,n,merge){
      const a=X(p),b=X(n),u=Y(p),v=Y(n);
      ctx.beginPath();ctx.moveTo(a,u);
      if(u===v)ctx.lineTo(b,v);
      else ctx.bezierCurveTo(a+(b-a)*.36,u,b-(b-a)*.36,v,b,v);
      const main=!n.ch.id&&!p.ch.id;
      ctx.globalAlpha=main ? .96 : dense ? .11 : .48;
      ctx.lineWidth=main ? 2.6 : dense ? .9 : 1.3;ctx.strokeStyle=color(merge?p:n);ctx.stroke()
    }
    for(const n of graph.nodes)for(const [j,h] of n.p.entries()){
      const p=graph.by.get(h);if(p&&!p.ch.hide)edge(p,n,j>0)
    }
    ctx.globalAlpha=1;
    for(const n of graph.nodes){
      ctx.fillStyle=color(n);
      ctx.beginPath();ctx.arc(X(n),Y(n),radius,0,Math.PI*2);ctx.fill()
    }
    ctx.font='12px "Segoe UI","Microsoft YaHei UI",sans-serif';ctx.fillStyle=colors.muted;
    const first=graph.nodes[0],last=graph.nodes.at(-1);
    ctx.fillText(first.localDay||'',x,height-79);
    ctx.textAlign='right';ctx.fillText(last.localDay||'',width-x,height-79);
    ctx.textAlign='left';
    const marks=new Set([graph.hd,selected]);
    for(const n of marks){
      if(!n||n.ch.hide)continue;
      const fill=n===graph.hd?colors.accent:colors.fg;
      ctx.fillStyle=fill;ctx.strokeStyle=colors.panel;ctx.lineWidth=2;
      ctx.beginPath();ctx.arc(X(n),Y(n),5,0,Math.PI*2);ctx.fill();ctx.stroke()
    }
    const head=graph.hd;
    if(head&&!head.ch.hide){
      const label='当前版本',w=ctx.measureText(label).width+18;
      const left=clamp(X(head)-w/2,6,width-6-w),top=Y(head)-34;
      ctx.fillStyle=colors.accent;ctx.beginPath();ctx.roundRect(left,top,w,23,6);ctx.fill();
      ctx.fillStyle='#fff';ctx.fillText(label,left+9,top+16)
    }
  }
  return {frame,needed,nearest,trace,render}
})();
if(typeof module!=='undefined'&&module.exports)module.exports=historyOverview;
