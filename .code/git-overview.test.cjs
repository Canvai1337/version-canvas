'use strict';
const test=require('node:test'),assert=require('node:assert/strict');
const {frame,needed,nearest,render}=require('../app/ui/git-overview.js');
const graph=(count,rows)=>{
  const nodes=Array.from({length:count},(_,i)=>({h:String(i),p:i?[String(i-1)]:[],
    ch:{ci:i%7,id:i%rows},x:160*i,y:170*(i%rows)}));
  return {nodes,w:(count-1)*160,by:new Map(nodes.map(n=>[n.h,n])),hd:nodes[0],rows}
};
test('全图同时覆盖极宽、极高、单行和详情展开后的提交区域',()=>{
  for(const [count,rows] of [[1,1],[1200,301],[20000,1],[2000,2000]]){
    const g=graph(count,rows);
    for(const [w,h] of [[418,435],[744,435],[1150,681],[1640,860]]){
      const box=frame(g,w,h,170);
      assert.ok(g.nodes.every(n=>n.x*box.k+box.x>0&&n.x*box.k+box.x<w&&n.y*box.ky+box.y>0&&n.y*box.ky+box.y<h-70));
      for(const i of [0,Math.floor(count/2),count-1]){
        const n=g.nodes[i];
        assert.equal(nearest(g,box,box.x+n.x*box.k,box.y+n.y*box.ky),n)
      }
    }
  }
});
test('正常项目保留可读的分段图，首尾或底部超出可见区域时才进入总览',()=>{
  const fit={k:.55,x:120,y:160};
  assert.equal(needed(graph(8,2),fit,1040,620,.55,170),false);
  assert.equal(needed(graph(60,1),fit,1040,620,.55,170),true);
  assert.equal(needed(graph(8,8),fit,1040,620,.55,170),true);
  assert.equal(needed(graph(0,1),fit,1040,620,.55,170),false)
});
test('图层实际绘制每个提交和父关系，不把缺失父节点连到其他位置',()=>{
  const g=graph(1200,301),box=frame(g,744,435,170);
  g.nodes[9].p.push('1','missing');
  const drawn={arc:0,edge:0};
  const ctx=new Proxy({measureText:()=>({width:60}),arc:()=>drawn.arc++,bezierCurveTo:()=>drawn.edge++,lineTo:()=>drawn.edge++},
    {get:(obj,key)=>obj[key]??(()=>{})});
  const canvas={style:{},getContext:()=>ctx};
  render(canvas,g,box,{lanes:['orange']},g.nodes[3],1.5);
  assert.equal(drawn.arc,1202);assert.equal(drawn.edge,1200);
  assert.equal(canvas.width,1116);assert.equal(canvas.height,653)
});
