'use strict';
// 发展路线和 Git 历史都按图上的连线走。来路只在当前图有效，每步都以仍可见的节点核对。
function createGraphCursor(){
  const forward=new Map();
  let last=null,vertical=null;
  // 发展路线用 id 标识节点，h 是高度。Git 视图中 h 才是提交号。
  const id=n=>n.id??n.h;
  const primary=n=>n.p?.[0]??n.n?.parent;
  return (items,here,key)=>{
    if(!here)return null;
    const from=id(here);
    if(last!==from){forward.clear();vertical=null}
    let target=null;
    if(key==='ArrowLeft'){
      const parent=primary(here);
      if(parent&&parent!==from)target=items.find(n=>id(n)===parent)||null;
      if(target)forward.set(parent,from)
    }else if(key==='ArrowRight'){
      const wanted=forward.get(from);
      let score=Infinity;
      for(const n of items){
        const direct=primary(n)===from;
        if(n===here||!direct&&!n.p?.includes(from))continue;
        if(id(n)===wanted){target=n;break}
        // 同一条线的直接后继优先，其次才是旁支和合入点。
        const rank=(direct?0:2)+(n.y===here.y?0:1);
        if(rank<score||rank===score&&Math.abs(n.x-here.x)<Math.abs(target.x-here.x)){target=n;score=rank}
      }
    }else if(key==='ArrowUp'||key==='ArrowDown'){
      const direction=key==='ArrowUp'?-1:1;
      if(vertical?.direction===-direction)target=items.find(n=>id(n)===vertical.from&&(n.y-here.y)*direction>0)||null;
      if(!target){
        let dy=Infinity,dx=Infinity;
        for(const n of items){
          const h=(n.y-here.y)*direction,d=Math.abs(n.x-here.x);
          if(h>0&&(h<dy||h===dy&&d<dx)){target=n;dy=h;dx=d}
        }
      }
      if(target){vertical={from,direction};forward.clear()}
    }
    if(target){
      if(key==='ArrowLeft'||key==='ArrowRight')vertical=null;
      last=id(target)
    }
    return target
  }
}
