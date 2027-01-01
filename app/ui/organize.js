'use strict';
// 只构建视图索引。目录、工作树、批注和备份仍归原项目 ID，不写入任何归属或权限。
function organizeProjects(projects,preferences={}){
  const anchors=new Map(),parent=new Map(),children=new Map(),eligible=new Map();
  const pref=p=>preferences[p.id]||{};
  const paths=p=>Array.isArray(p.locations)?p.locations:[];
  // 路径来自扫描器，以登记别名开头。逐级取父目录，避免按名称、部分路径或盘符猜测。
  for(const p of projects){
    if(!p.git&&p.level!=='C'&&!p.ignored)continue;
    const c=pref(p);
    const accept=p.git&&!p.missing&&!p.ignored&&p.level!=='C'&&!c.archived&&!c.experiment;
    for(const dir of paths(p))anchors.set(dir,accept&&!anchors.has(dir)?p:null)
  }
  for(const p of projects){
    const c=pref(p);
    if(p.git||p.ignored||p.locked||p.missing||p.hasMissingRefs||p.level==='C'||paths(p).length!==1)continue;
    let dir=p.locations[0];
    while(dir.includes('/')){
      dir=dir.slice(0,dir.lastIndexOf('/'));
      if(anchors.has(dir))break
    }
    const owner=anchors.get(dir);
    if(!owner||owner.id===p.id)continue;
    eligible.set(p.id,owner.id);
    if(c.standalone||c.pin||c.favorite||c.experiment||c.archived)continue;
    parent.set(p.id,owner.id);
    if(!children.has(owner.id))children.set(owner.id,[]);
    children.get(owner.id).push(p)
  }
  return {parent,children,eligible}
}
// 只在重名时添加可辨认的上级路径，不用随机编号让人猜位置。
function projectLabels(projects){
  const groups=new Map(),labels=new Map();
  for(const p of projects){
    if(!groups.has(p.name))groups.set(p.name,[]);
    groups.get(p.name).push(p)
  }
  for(const [name,group] of groups){
    if(group.length===1)continue;
    const rows=group.map(p=>({id:p.id,parts:(p.locations?.[0]||'').split('/').slice(0,-1)}));
    const limit=Math.max(1,...rows.map(r=>r.parts.length));
    for(let depth=1;depth<=limit;depth++){
      const counts=new Map();
      for(const r of rows){r.trail=r.parts.slice(-depth).join('/');counts.set(r.trail,(counts.get(r.trail)||0)+1)}
      for(const r of rows)if(!labels.has(r.id)&&counts.get(r.trail)===1&&r.trail)labels.set(r.id,name+' · '+r.trail)
    }
    for(const p of group)if(!labels.has(p.id))labels.set(p.id,name+' · '+(p.locations?.[0]||p.id))
  }
  return labels
}
if(typeof module!=='undefined'&&module.exports)module.exports={organizeProjects,projectLabels};
