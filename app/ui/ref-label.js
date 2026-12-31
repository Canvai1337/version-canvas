'use strict';
// 操作始终使用原始分支名。窄处只从中间省略，末尾的版本号和方案名仍可读。
const refLabel=(()=>{
  const segment=typeof Intl.Segmenter==='function'?new Intl.Segmenter('zh',{granularity:'grapheme'}):null;
  const parts=s=>segment&&/[\p{Mark}\u200d\uD800-\uDBFF]/.test(s)?Array.from(segment.segment(s),r=>r.segment):[...s];
  const weight=g=>/^[\x00-\xff]$/.test(g)?0.59:1;
  function split(text,max=5.5){
    const chars=parts(text);
    let n=chars.length,w=0;
    while(n>0&&w+weight(chars[n-1])<=max){
      const c=chars[--n];w+=weight(c);
      if(w>=2.5&&/[-_./]/.test(c))break
    }
    return [chars.slice(0,n).join(''),chars.slice(n).join('')]
  }
  function set(label,text){
    label.replaceChildren();
    label.classList.add('vc-ref-name');
    const [start,end]=split(text);
    for(const [part,name] of [[start,'vc-ref-start'],[end,'vc-ref-end']]){
      if(!part)continue;
      const span=document.createElement('span');
      span.className=name;span.textContent=part;label.append(span)
    }
    label.setAttribute('aria-label',text);
    return label
  }
  function compact(text,limit){
    if(text.length<=limit)return text;
    const measure=s=>parts(s).reduce((sum,c)=>sum+weight(c),0);
    if(measure(text)<=limit)return text;
    const [head,end]=split(text,limit*.46);
    const room=limit-measure(end)-1;
    let start='',w=0;
    for(const c of parts(head)){
      w+=weight(c);if(w>room)break;
      start+=c
    }
    return start+'…'+end
  }
  function choices(names){
    const totals=new Map();
    const shorter=names.map(name=>{
      const s=compact(name,11);totals.set(s,(totals.get(s)||0)+1);return s
    });
    return shorter.map((s,i)=>totals.get(s)===1?s:names[i])
  }
  return {set,compact,split,choices}
})();
