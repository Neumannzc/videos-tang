'use strict';
if(location.protocol!=='file:'){
 $('downloadOpen').href='http://127.0.0.1:18766/';
 $('downloadOpen').title='请先运行 ./dowloud-materials/启动.sh 启动下载器';
}
function node(tag,cls,content){
 const el=document.createElement(tag);
 if(cls)el.className=cls;
 if(content!=null)el.textContent=content;
 return el;
}
function symbol(key){const el=node('i');el.innerHTML=icon(key);return el;}
function link(url,label){
 const a=node('a','',label);
 a.href=url;a.target='_blank';a.rel='noopener noreferrer';
 return a;
}
function videoData(item){
 const r={comments:[],...item,...extras[item.key]};
 r.author ||= '未知 UP 主';
 r.title ||= r.key;
 r.group=r.batch||r.saved.slice(0,10);
 return r;
}
const videos=catalog.map(videoData);
const noteFor=r=>r.note||{
 title:r.title+(r.page>1?' · P'+r.page:''),tags:[r.topic],clips:[],
 point:'',story:r.description&&r.description!=='-'?r.description:'',why:''
};
const notes=videos.map(noteFor);
const scope=$('scope');
const scopes=new Map();
function rebuildScopes(){
const selected=scope.value;
scopes.clear();
scope.replaceChildren();
scopes.set('',videos.map((_,i)=>i));
scope.add(new Option('全部素材 · '+videos.length,''));
for(const [group,label] of [['topic','素材主题'],['group','下载批次']]){
 const menu=node('optgroup');menu.label=label;
 const groups=new Map();
 videos.forEach((r,i)=>{
   const id=group+':'+r[group]+(group==='group'?'/'+r.topic:'');
   if(!groups.has(id))groups.set(id,[]);
   groups.get(id).push(i);
 });
 for(const [id,ids] of groups){
   const r=videos[ids[0]];
   const date=r.group.slice(0,16).replace('T',' ');
   const text=group==='topic'?r.topic:date+' · '+r.topic;
   menu.append(new Option(text+' · '+ids.length,id));
   scopes.set(id,ids);
 }
 scope.append(menu);
}
scope.value=scopes.has(selected)?selected:'';
scope.disabled=!videos.length;
}
rebuildScopes();
function addToLibrary(item){
 if(videos.some(v=>v.key===item.key))return;
 const r=videoData(item);
 videos.unshift(r);notes.unshift(noteFor(r));
 rebuildScopes();
 if(current<0){
  document.querySelector('main').hidden=false;
  $('emptyLibrary').hidden=true;
  select(0);
 }else{
  current++;
  list();
  if(modal.open)renderResults();
 }
}
scope.onchange=()=>{
 filter='全部';tab(false);select(scopes.get(scope.value)[0]);$('playlist').scrollTop=0;
};
const pad=n=>String(n).padStart(2,'0');
const stamp=t=>pad(Math.floor(t/60))+':'+pad(Math.floor(t%60));
const metric=n=>n==null?'—':n<10000?n.toLocaleString('zh-CN'):(n/10000).toFixed(1)+'万';
const narrow=()=>matchMedia('(max-width:900px)').matches;
const movie=$('movie'),player=$('player'),seek=$('seek'),modal=$('modal');
let current=-1,filter='全部',speed=1,hideTimer,mode;
const saved=new Set();
try{JSON.parse(localStorage.getItem('geng.saved')||'[]').forEach(id=>saved.add(id));}catch{}
function mark(){
 const active=saved.has(videos[current].key);
 $('save').setAttribute('aria-pressed',active);
 $('saveLabel').textContent=active?'已收藏':'收藏';
 $('save').title=active?'取消收藏':'收藏视频';
}
$('save').onclick=()=>{
 const key=videos[current].key;
 if(saved.has(key))saved.delete(key);else saved.add(key);
 mark();
 try{localStorage.setItem('geng.saved',JSON.stringify([...saved]));toast(saved.has(key)?'已加入我的收藏':'已取消收藏');}
 catch{toast('收藏修改仅在当前页面有效');}
};
function tab(comments){
 $('collection').hidden=comments;$('comments').hidden=!comments;
 $('listTab').setAttribute('aria-pressed',!comments);
 $('commentsTab').setAttribute('aria-pressed',comments);
}
$('listTab').onclick=()=>tab(false);
$('jumpList').onclick=()=>{
 tab(false);
 $('panel').scrollIntoView({block:'start'});
};
$('commentsTab').onclick=()=>tab(true);
$('jumpComments').onclick=$('showComments').onclick=()=>{
 tab(true);$('panel').scrollIntoView({block:narrow()?'start':'nearest'});$('comments').scrollTop=0;
};
function row(i,match){
 const r=videos[i],n=notes[i];
 const el=node('button','video-row'+(i===current?' current':''));
 el.title=r.title;if(i===current)el.setAttribute('aria-current','true');
 const thumb=node('span','thumb'),img=node('img');
 img.loading='lazy';if(r.poster)img.src=r.poster;else img.hidden=true;img.alt='';if(r.bvid==='BV1U5UQzeE18')img.style.objectPosition='50% 40%';
 thumb.append(img,node('small','',stamp(Math.round(r.seconds))));
 const box=node('span','rowText'),meta=node('span','rowMeta');
 meta.append(symbol('video'),metric(r.views),node('b','',r.author));
 box.append(node('span','rowTitle',n.title),meta);
 if(match)box.append(node('small','','评论 · '+match));
 const rank=node('span','rank',pad(i+1));
 if(i===current){
  rank.replaceChildren(...[1,2,3,4].map(()=>node('i')));
  rank.setAttribute('aria-label','当前视频');
 }
 el.append(rank,thumb,box);
 el.onclick=()=>{
   if(modal.open){modal.close();scope.value='';filter='全部';}
   tab(Boolean(match));select(i,!match);
   if(match){
    const entry=[...$('comments').querySelectorAll('p')].find(p=>p.textContent===match);
    if(entry){entry.classList.add('matched');entry.scrollIntoView({block:'nearest'});}
    if(narrow())$('panel').scrollIntoView({block:'start'});
    return;
   }
   if(narrow()||player.getBoundingClientRect().top<document.querySelector('header').offsetHeight)player.scrollIntoView({block:'start'});
 };
 return el;
}
function filtered(){
 return scopes.get(scope.value).filter(i=>filter==='全部'||notes[i].tags.includes(filter));
}
function list(reveal=false){
 $('filters').replaceChildren();
 const ids=scopes.get(scope.value);
 const labels=new Set(ids.map(i=>notes[i].tags[0]));
 const preferred=['做题王','春晚小品','漫威','梗科普'].filter(t=>ids.some(i=>notes[i].tags.includes(t)));
 const categories=[...new Set([...preferred,...labels])];
 $('filters').hidden=categories.length<=1;
 for(const label of new Set(['全部',...categories])){
  const btn=node('button','',label);
  btn.setAttribute('aria-pressed',filter===label);
  btn.onclick=()=>{filter=label;list();$('playlist').scrollTop=0;};
  $('filters').append(btn);
 }
 const box=$('playlist'),old=box.scrollTop;
 const shown=filtered();
 $('listCount').textContent=shown.length;
 $('summary').textContent='素材库共 '+videos.length+' 条　·　当前列表 '+shown.length+' 条　·　按下载批次从新到旧排列';
 box.replaceChildren(...shown.map(i=>row(i)));
 box.scrollTop=old;
 const active=box.querySelector('.current');
 if(active&&reveal&&!narrow()){
   const a=active.getBoundingClientRect(),b=box.getBoundingClientRect();
   if(a.top<b.top)box.scrollTop+=a.top-b.top;
   if(a.bottom>b.bottom)box.scrollTop+=a.bottom-b.bottom;
 }
}
function comments(r){
 const box=$('comments');
 box.replaceChildren();$('count').textContent=r.comments.length;
 const top=r.comments.reduce((prev,c)=>!prev||c.likes>prev.likes?c:prev,null);
 $('featured').hidden=!top;
 if(top){
  const who=node('div','source');
  who.append(node('span','',top.name),symbol('like'),metric(top.likes));
  $('featured').replaceChildren(node('p','',top.text),who);
 }
 [...r.comments].sort((a,b)=>b.likes-a.likes).forEach(c=>{
   const card=node('section','comment'),head=node('div','commentHead'),foot=node('div','commentFoot');
   head.append(node('span','avatar',Array.from(c.name)[0]),node('b','',c.name),node('small','',c.date));
   const original=link(r.url+'#reply'+c.id,'查看原评');original.append(symbol('external'));
   foot.append(symbol('like'),metric(c.likes),'  ·  '+c.replies+' 条回复',original);
   card.append(head,node('p','',c.text),foot);
   box.append(card);
 });
 if(r.comments.length){
  box.append(node('div','info','采集于 '+r.time+'（北京时间）。这里展示公开接口返回的 '+r.comments.length+' 条一级评论，按点赞数排列，不代表全部观众。'));
 }else{
  const msg=node('div','empty',r.time?'采集时未返回公开评论。':'暂无本地评论快照。');
  msg.append(node('br'),link(r.url+'#comment','去 B 站查看评论 ↗'));box.append(msg);
 }
 box.scrollTop=0;
}
function select(i,play=false){
 const r=videos[i],n=notes[i];
 if(current===i){if(play)start();list(true);comments(r);return;}
 current=i;movie.pause();$('problem').hidden=true;$('poster').hidden=false;
 if(r.poster)$('poster').src=r.poster;else $('poster').hidden=true;
 $('poster').classList.toggle('vertical',r.height>r.width);
 $('ambient').hidden=!r.poster||r.width/r.height>1.71;
 if(!$('ambient').hidden)$('ambient').src=r.poster;
 movie.src=r.path.split('/').map(encodeURIComponent).join('/');movie.playbackRate=speed;movie.setAttribute('aria-label',r.title);
 $('center').hidden=false;$('now').textContent='00:00';$('total').textContent=stamp(Math.round(r.seconds));seek.max=r.seconds;progress(0);
 $('title').textContent=n.title;$('title').title=r.title;
 $('author').textContent=r.author;$('views').textContent=metric(r.views)+' 播放';$('likes').textContent=metric(r.likes)+' 赞';$('date').textContent=r.published||r.saved.slice(0,10)+' 入库';
 $('likes').parentElement.hidden=r.likes==null;
 $('views').parentElement.hidden=r.views==null;
 $('noteTitle').textContent=r.note?'为什么这个梗会火？':'视频信息';
 $('discussion').hidden=!n.observation;
 $('original').href=r.url;$('original').title=r.title;
 $('tags').replaceChildren(...n.tags.map(t=>node('span','','# '+t)));
 const intro=node('p');
 if(r.note){
  intro.append(node('strong','',n.point+' '),n.story);
  $('explain').replaceChildren(intro,node('p','',n.why));
 }else{
  intro.textContent=[r.key,r.width+' × '+r.height,r.saved.slice(0,16).replace('T',' ')+' 入库'].join('　·　');
  $('explain').replaceChildren(intro);
  if(n.story)$('explain').append(node('p','',n.story));
 }
 $('observation').textContent=n.observation;
 $('sceneTitle').hidden=!n.clips.length;
 $('markers').replaceChildren();
 $('clips').replaceChildren(...n.clips.map(([sec,name])=>{
   const btn=node('button','scene');
   const frame=node('span','frame'),pic=node('img'),text=node('span','sceneText');
   pic.alt='';pic.loading='lazy';
   pic.onerror=()=>{pic.onerror=null;if(r.poster)pic.src=r.poster;else pic.hidden=true;};
   pic.src='assets/scenes/'+r.key+'-'+sec+'.jpg';
   frame.append(pic,symbol('play'));
   text.append(node('b','',stamp(sec)),node('span','',name));
   btn.append(frame,text);
   const dot=node('button','marker');
   dot.style.left=(100*sec/r.seconds)+'%';
   dot.setAttribute('aria-label','跳至 '+stamp(sec)+' '+name);
   dot.dataset.tip=stamp(sec)+'  '+name;
   if(sec/r.seconds<.2)dot.classList.add('early');
   if(sec/r.seconds>.8)dot.classList.add('late');
   $('markers').append(dot);
   btn.onclick=dot.onclick=()=>{
    movie.currentTime=sec;start();
    if(!document.fullscreenElement)player.scrollIntoView({block:'nearest'});
   };
   return btn;
 }));
 mark();list(true);comments(r);showControls();
 document.title='棠爬-B站 · '+n.title;
 if(play)start();
}
function renderResults(){
 const term=mode==='saved'?'':$('query').value.toLowerCase().trim();
 const items=[];
 videos.forEach((r,i)=>{
  if(mode==='saved'&&!saved.has(r.key))return;
  const match=term&&r.comments.find(c=>(c.text+' '+c.name).toLowerCase().includes(term));
  const n=notes[i];
  if(term&&!match&&![r.title,r.author,r.key,r.topic,r.group,n.title,n.tags.join(' '),n.point,n.story,n.why].some(s=>s.toLowerCase().includes(term)))return;
  items.push(row(i,match?match.text:''));
 });
 $('results').replaceChildren(...items.length?items:[node('div','empty',mode==='saved'?'还没有收藏。点击视频标题旁的书签即可收藏。':'没有匹配的视频或评论')]);
 $('results').scrollTop=0;
}
function openDialog(savedOnly){
 mode=savedOnly?'saved':'search';
 $('query').hidden=savedOnly;$('query').value='';
 $('modalTitle').textContent=savedOnly?'我的收藏':'搜索视频与评论';
 renderResults();modal.showModal();if(!savedOnly)$('query').focus();
}
$('savedOpen').onclick=()=>openDialog(true);
$('searchOpen').onclick=()=>openDialog(false);
$('query').oninput=renderResults;
$('close').onclick=()=>modal.close();
modal.onclick=e=>{if(e.target===modal){const b=modal.getBoundingClientRect();if(e.clientX<b.left||e.clientX>b.right||e.clientY<b.top||e.clientY>b.bottom)modal.close();}};
function showControls(){
 player.classList.remove('idle');clearTimeout(hideTimer);
 if(!movie.paused&&$('rates').hidden)hideTimer=setTimeout(()=>player.classList.add('idle'),3000);
}
function progress(t){
 seek.value=t;seek.style.setProperty('--fill',100*t/seek.max+'%');
 $('now').textContent=stamp(t);seek.setAttribute('aria-valuetext',stamp(t));
}
function start(){
 movie.playbackRate=speed;
 movie.play().catch(err=>{if(err.name!=='AbortError')toast('请点击播放器重试');});
}
function toggle(){if(movie.paused)start();else movie.pause();}
function playState(){
 const paused=movie.paused;document.body.classList.toggle('playing',!paused);$('center').hidden=!paused||Boolean(movie.error);
 $('play').innerHTML=icon(paused?'play':'pause');
 $('play').title=paused?'播放':'暂停';showControls();
}
movie.onloadedmetadata=()=>{seek.max=movie.duration;movie.playbackRate=speed;};
movie.ontimeupdate=()=>progress(movie.currentTime);
movie.onplay=movie.onpause=playState;
movie.onplaying=movie.onseeked=()=>{$('poster').hidden=true;};
movie.onerror=()=>{$('problem').hidden=false;$('center').hidden=true;};
player.onpointermove=player.onfocusin=showControls;
movie.onclick=()=>{if(player.classList.contains('idle')&&matchMedia('(pointer:coarse)').matches)showControls();else toggle();};
$('center').onclick=$('play').onclick=toggle;
$('next').onclick=()=>{
 const ids=filtered();
 const i=ids[(ids.indexOf(current)+1)%ids.length];
 if(i===current)movie.currentTime=0;
 select(i,true);
};
seek.oninput=()=>{movie.currentTime=+seek.value;progress(+seek.value);showControls();};
$('mute').onclick=()=>{if(!movie.volume){movie.volume=1;movie.muted=false;}else movie.muted=!movie.muted;};
$('vol').oninput=()=>{movie.volume=+$('vol').value;movie.muted=false;};
movie.onvolumechange=()=>{
 const level=movie.muted?0:movie.volume;
 $('vol').value=level;$('vol').style.setProperty('--fill',level*100+'%');
 $('mute').innerHTML=icon(level?'volume':'mute');$('mute').title=level?'静音':'取消静音';
};
function rates(open){
 $('rates').hidden=!open;$('speed').setAttribute('aria-expanded',open);showControls();
}
for(const s of [2,1.75,1.5,1.25,1,.75,.5]){
 const b=node('button','',s+'×');b.setAttribute('aria-pressed',s===speed);
 b.onclick=()=>{
  movie.playbackRate=speed=s;
  $('speed').textContent=s===1?'倍速':s+'×';
  [...$('rates').children].forEach(btn=>btn.setAttribute('aria-pressed',btn===b));
  rates(false);
 };
 $('rates').append(b);
}
$('speed').onclick=()=>rates($('rates').hidden);
document.addEventListener('click',e=>{if(!$('rates').hidden&&!e.target.closest('#rates,#speed'))rates(false);});
if(!document.pictureInPictureEnabled)$('pip').hidden=true;
$('pip').onclick=async()=>{
 try{if(document.pictureInPictureElement)await document.exitPictureInPicture();
 else{if(movie.paused)start();await movie.requestPictureInPicture();}}
 catch{toast('浏览器暂不支持画中画');}
};
$('full').onclick=()=>{
 if(document.fullscreenElement)document.exitFullscreen();
 else if(player.requestFullscreen)player.requestFullscreen().catch(()=>toast('无法进入全屏'));
 else if(movie.webkitEnterFullscreen)movie.webkitEnterFullscreen();
};
document.onfullscreenchange=()=>{
 $('full').innerHTML=icon(document.fullscreenElement?'exit':'full');
 $('full').title=document.fullscreenElement?'退出全屏':'全屏';showControls();
};
movie.ondblclick=()=>$('full').click();
document.addEventListener('keydown',e=>{
 if(!videos.length||document.querySelector('dialog[open]')||e.ctrlKey||e.altKey||e.metaKey)return;
 if(e.key==='/'){e.preventDefault();openDialog(false);return;}
 if(e.key==='Escape')rates(false);
 if(e.target.closest('input,button,a,select'))return;
 if(e.key===' '){e.preventDefault();toggle();}
 if(['ArrowLeft','ArrowRight'].includes(e.key)){
  e.preventDefault();movie.currentTime=Math.max(0,movie.currentTime+(e.key==='ArrowLeft'?-5:5));showControls();
 }
 if(e.key==='f')$('full').click();
 if(e.key==='m')$('mute').click();
});
if(videos.length){
 const key=new URLSearchParams(location.search).get('video');
 select(Math.max(0,videos.findIndex(v=>v.key===key)));
}
else{
 document.querySelector('main').hidden=true;
 $('emptyLibrary').hidden=false;scope.disabled=true;
}
