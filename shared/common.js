const $ = id => document.getElementById(id);
const paths = {
  settings:'<path d="m9.5 2-.7 2.6-2 1.1-2.5-.6-2.5 4.3 1.9 1.9v1.5l-1.9 1.9L4.3 19l2.5-.7 2 1.1.7 2.6h5l.7-2.6 2-1.1 2.5.7 2.5-4.3-1.9-1.9v-1.5l1.9-1.9-2.5-4.3-2.5.6-2-1.1-.7-2.6Z"/><circle cx="12" cy="12" r="3.4"/>',
  download:'<path d="M12 3v12m-5-5 5 5 5-5M3 15v4q0 2 2 2h14q2 0 2-2v-4"/>',
  calendar:'<path d="M5 5h14q2 0 2 2v12q0 2-2 2H5q-2 0-2-2V7q0-2 2-2M3 10h18M8 3v4m8-4v4M7 14h2m3 0h2M7 17h2"/>',
  bookmark:'<path d="M5 4Q5 2.8 6.5 2.8H17.5Q19 2.8 19 4V21L12 16.4 5 21Z"/>',
  exit:'<path d="M9 4v5H3 M21 9h-6V4 M15 20v-5h6 M3 15h6v5"/>',
  pip:'<path d="M3 4.5h18v15H3z M11 11h7v5h-7z"/>',
  like:'<path d="M7 10l4-4 1-4q4-1 3 7h5q2 0 1.5 3l-1.5 7q-.5 2-3 2H7z M7 10H3v11h4"/>',
  chat:'<path d="M7 19 3 22v-6Q2 15 2 13V8q0-5 5-5h10q5 0 5 5v6q0 5-5 5z M7 11h.4M12 11h.4M17 11h.4"/>',
  list:'<path d="M3 5h17M3 12h9M3 19h9M16 10l6 4.5-6 4.5z"/>',
  spark:'<path d="M9.7 4.5C10.8 10 12.1 11.7 18 13C12.1 14.3 10.8 16 9.7 21.5C8.4 16 7 14.3 1.5 13C7 11.7 8.4 10 9.7 4.5ZM18.8 1.8Q19.25 5.2 22.5 5.8Q19.25 6.3 18.8 9.8Q18.2 6.3 15 5.8Q18.2 5.2 18.8 1.8Z" fill="currentColor" stroke-width="1"/>',
  light:'<circle cx="12" cy="12" r="4.2"/><path d="M12 2v2m0 16v2M2 12h2m16 0h2M4.9 4.9l1.4 1.4m11.4 11.4 1.4 1.4m0-14.2-1.4 1.4M6.3 17.7l-1.4 1.4"/>',
  dark:'<path d="M21.1 14.3A9.5 9.5 0 0 1 9.7 2.9a9.2 9.2 0 1 0 11.4 11.4Z"/>',
  system:'<rect x="2.5" y="4" width="19" height="13.5" rx="2.2"/><path d="M12 18v3m-4 0h8"/>',
  timeline:'<path d="M3 5v2m4-2v1m5-3v18m5-16v1m4-1v2M9 11H3v7h6m6-7h6v7h-6"/>',
  library:'<path d="M5 6h14M8 3h8"/><rect x="2" y="9" width="20" height="12" rx="2"/><path d="m11 13 3 2-3 2z"/>',
  shield:'<path d="M12 2C9 4 6 5 4 5v6q0 7 8 11 8-4 8-11V5c-3 0-6-1-8-3Z"/><path d="m9 12 2 2 4-4"/>',
  sound:'<path d="M2 10v4m4-7v10m4-14v18m4-16v14m4-12v10m4-7v4"/>',
  scissors:'<circle cx="6" cy="6" r="3"/><circle cx="6" cy="18" r="3"/><path d="M8.3 8.3 21 21M8.3 15.7 21 3m-7 11-2-2"/>',
  grid:'<rect x="3" y="3" width="7" height="7" rx="1.4"/><rect x="14" y="3" width="7" height="7" rx="1.4"/><rect x="3" y="14" width="7" height="7" rx="1.4"/><rect x="14" y="14" width="7" height="7" rx="1.4"/>',
  keyboard:'<rect x="2" y="5" width="20" height="14" rx="2"/><path d="M6 9h.1M10 9h.1M14 9h.1M18 9h.1M6 12h.1M10 12h.1M14 12h.1M18 12h.1M8 15.5h8"/>',
  power:'<path d="M12 2v10m6.4-6.4a9 9 0 1 1-12.8 0"/>',
  folder:'<path d="M3 18V6a2 2 0 0 1 2-2h5l2.5 2.8H19A2 2 0 0 1 21 9v9a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2Z"/>',
  open:'<path d="M2 18V6a2 2 0 0 1 2-2h5l2.5 2.8H18a2 2 0 0 1 2 2M2 18l2.5-6.6H22l-2.6 7.4a2 2 0 0 1-2 1.2H4a2 2 0 0 1-2-2Z"/>',
  down:'<path d="m6 9 6 6 6-6"/>',right:'<path d="m9 6 6 6-6 6"/>',back:'<path d="M20 12H4m7-7-7 7 7 7"/>',
  search:'<circle cx="10.5" cy="10.5" r="7"/><path d="m16 16 5 5"/>',
  plus:'<path d="M5 12h14M12 5v14"/>', minus:'<path d="M5 12h14"/>',
  film:'<rect x="3" y="3" width="18" height="18" rx="2"/><path d="M7.5 3v18m9-18v18M3 8h4m10 0h4M3 16h4m10 0h4M8 12h8"/>',
  video:'<rect x="2" y="4" width="20" height="16" rx="3"/><path d="m10 9 5 3-5 3Z"/>',
  play:'<path fill="currentColor" stroke="none" d="M5 4.8c0-1.4 1.3-2.1 2.6-1.4l12.1 7.1c1.3.8 1.3 2.2 0 3L7.6 20.6C6.3 21.3 5 20.6 5 19.2Z"/>',
  pause:'<path fill="currentColor" stroke="none" d="M5 4h5v16H5zm9 0h5v16h-5z"/>',
  stop:'<rect x="5" y="5" width="14" height="14" rx="1.5" fill="currentColor"/>',
  prev:'<path d="M5 5v14m14-1-9-6 9-6Z" stroke-width="2"/>', next:'<path d="M19 5v14M5 18l9-6-9-6Z" stroke-width="2"/>',
  volume:'<path d="M3 9v6h4l5 4V5L7 9Zm13-1a6 6 0 0 1 0 8m3-11a10 10 0 0 1 0 14"/>',
  mute:'<path d="M3 9v6h4l5 4V5L7 9Zm13 1 5 5m0-5-5 5"/>',
  full:'<path d="M4 9V4h5m6 0h5v5m0 6v5h-5m-6 0H4v-5"/>',
  fit:'<path d="M3 5v14M21 5v14M6 12h12M9 9l-3 3 3 3m6-6 3 3-3 3"/>',
  start:'<path d="M10 4H5v16h5m11-8H9m4-4-4 4 4 4"/>',end:'<path d="M14 4h5v16h-5M3 12h12m-4-4 4 4-4 4"/>',
  preview:'<path d="M6 4H3v16h3M18 4h3v16h-3M10 8l6 4-6 4Z"/>',
  clock:'<circle cx="12" cy="12" r="9"/><path d="M12 7v5l3 2"/>',
  reload:'<path d="M4 10a8.3 8.3 0 1 1 1.5 7m-2-12v5h5"/>',
  reset:'<path d="M3 10a9 9 0 1 1 2 8M3 4v6h6"/>',
  sliders:'<path d="M3 7h3m6 0h9M3 17h9m6 0h3"/><circle cx="9" cy="7" r="3"/><circle cx="15" cy="17" r="3"/>',
  save:'<path d="M4 5a2 2 0 0 1 2-2h10l5 5v11a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2Zm4 16v-8h9v8M8 3v5h7V3"/>',
  close:'<path d="m6 6 12 12M6 18 18 6"/>', check:'<path d="m4 12 5 5L20 6"/>',
  copy:'<rect x="8" y="8" width="13" height="13" rx="2"/><path d="M15 5V3H5a2 2 0 0 0-2 2v10h2"/>',
  pen:'<path d="m14 5 5 5M4 16l-.8 4.8L8 20 21 7a1.5 1.5 0 0 0 0-2l-2-2a1.5 1.5 0 0 0-2 0Z"/>',
  trash:'<path d="M3 6h18m-16 0 1 14h12l1-14M9 6V3h6v3m-5 4v6m4-6v6"/>',
  arrow:'<path d="M5 12h14m-6-6 6 6-6 6"/>',
  external:'<path d="M14 4h6v6m0-6L10 14M9 5H4v15h15v-5"/>',
  db:'<ellipse cx="12" cy="5" rx="8" ry="3"/><path d="M4 5v14a8 3 0 0 0 16 0V5M4 12a8 3 0 0 0 16 0"/>',
  layers:'<path d="m12 3 10 5-10 5L2 8Zm-10 9 10 5 10-5M2 16l10 5 10-5"/>',
  tag:'<path d="M3 4v8l9 9 9-9-9-9H4Z"/><circle cx="8" cy="8" r="1"/>',
};
function icon(name, size=18) {
  return '<svg aria-hidden="true" width="'+size+'" height="'+size+'" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round">'+paths[name]+'</svg>';
}
const esc = value => String(value).replace(/[&<>"']/g, c=>({'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'}[c]));
function bytes(n) {
  const unit = Math.min(Math.floor(Math.log(Math.max(1,n))/Math.log(1024)),4);
  return +(n/1024**unit).toFixed(1)+' '+['B','KB','MB','GB','TB'][unit];
}
let toastTimer;
function toast(message, error=false, action, handler) {
  const t = $('toast');
  clearTimeout(toastTimer);
  t.className = error ? 'error' : '';
  t.innerHTML = icon(error?'close':'check')+'<span>'+esc(message)+'</span>';
  if(action) {
    const b = document.createElement('button');
    b.textContent=action;
    b.onclick=()=>{ t.hidden=true; handler(); };
    t.append(b);
  }
  t.hidden=false;
  toastTimer=setTimeout(()=>t.hidden=true,action?6000:3600);
}
function report(e){ toast(e.message || e,true); }

// Localhost ports share a host-only cookie. Offline pages use local storage.
const appearance = (() => {
  const labels={light:'浅色',dark:'深色',system:'跟随系统'};
  const system=matchMedia('(prefers-color-scheme: dark)');
  const key='tangjian_appearance';
  let mode;
  function read(){
    let value;
    try {
      const cookie=document.cookie.split('; ').find(item=>item.startsWith(key+'='));
      value=cookie?.slice(key.length+1) || localStorage.getItem(key) || localStorage.getItem('geng.theme');
    } catch {}
    return Object.hasOwn(labels,value)?value:'system';
  }
  function apply(value){
    mode=value;
    const theme=mode==='system'?(system.matches?'dark':'light'):mode;
    document.documentElement.dataset.theme=theme;
    document.querySelectorAll('[data-mode]').forEach(btn=>{
      btn.setAttribute('aria-pressed',String(btn.dataset.mode===mode));
    });
  }
  function change(value){
    apply(value);
    if(location.protocol!=='file:')document.cookie=key+'='+mode+'; Path=/; SameSite=Strict; Max-Age=31536000';
    try{localStorage.setItem(key,mode);}catch{}
  }
  function mount(){
    const picker=document.querySelector('.theme-picker');
    if(!picker)return;
    for(const [value,label] of Object.entries(labels)){
      const button=document.createElement('button');
      button.className='icon';
      button.type='button';
      button.dataset.mode=value;
      button.dataset.label=label;
      button.setAttribute('aria-label',label);
      button.innerHTML=icon(value,17);
      button.onclick=()=>change(value);
      picker.append(button);
    }
    apply(mode);
  }
  const sync=()=>apply(read());
  sync();
  system.addEventListener('change',()=>{if(mode==='system')apply(mode);});
  window.addEventListener('pageshow',sync);
  window.addEventListener('focus',sync);
  window.addEventListener('storage',e=>{if(e.key===key)sync();});
  document.addEventListener('visibilitychange',()=>{if(!document.hidden)sync();});
  window.cookieStore?.addEventListener('change',e=>{
    if(e.changed.some(c=>c.name===key))sync();
  });
  return {mount};
})();

document.addEventListener('DOMContentLoaded',()=>{
  appearance.mount();
  document.querySelectorAll('[data-icon]').forEach(el=>el.innerHTML=icon(el.dataset.icon,el.dataset.size||18));
  document.querySelectorAll('[data-close]').forEach(b=>b.onclick=()=>b.closest('dialog').close());
  document.querySelectorAll('dialog').forEach(d=>d.addEventListener('click',e=>{
    if(e.target===d && !d.matches(':hover'))d.close();
  }));
});
