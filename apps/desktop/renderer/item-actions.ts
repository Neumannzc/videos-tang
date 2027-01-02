import type {KeyboardEvent,MouseEvent} from 'react'

// Follow the rendered positions so navigation works with both column-first
// desktop icons and a responsive, row-first grid or list.
function neighbor(button:HTMLButtonElement,key:string){
  const horizontal=key==='ArrowLeft'||key==='ArrowRight'
  const direction=key==='ArrowLeft'||key==='ArrowUp'?-1:1
  const {x,y,width,height}=button.getBoundingClientRect()
  let closest:HTMLButtonElement|undefined,best=Infinity
  for(const item of document.querySelectorAll<HTMLButtonElement>('[data-item="'+button.dataset.item+'"]')){
    if(item===button||!item.getClientRects().length)continue
    const r=item.getBoundingClientRect()
    const dx=r.x-x+(r.width-width)/2,dy=r.y-y+(r.height-height)/2
    const distance=direction*(horizontal?dx:dy),cross=Math.abs(horizontal?dy:dx)
    if(distance<5||distance+cross*3>=best)continue
    best=distance+cross*3
    closest=item
  }
  return closest
}

export function itemActions(group:'desktop'|'asset'|'project',selected:boolean,select:()=>void,open:()=>void,cancel?:()=>void){
  return {
    'data-item':group,'aria-pressed':selected,
    onClick(e:MouseEvent<HTMLButtonElement>){
      e.currentTarget.focus({preventScroll:true})
      select()
    },
    onDoubleClick(e:MouseEvent<HTMLButtonElement>){
      if(e.button===0)open()
    },
    onKeyDown(e:KeyboardEvent<HTMLButtonElement>){
      if(e.nativeEvent.isComposing||e.altKey)return
      const mod=e.ctrlKey||e.metaKey
      if(mod?e.key.toLowerCase()==='o'||e.key==='ArrowDown':e.key==='Enter'||e.key===' '){
        e.preventDefault()
        e.stopPropagation()
        if(!e.repeat)open()
      }else if(!mod&&e.key==='Escape'&&cancel){
        e.preventDefault()
        e.stopPropagation()
        cancel()
        e.currentTarget.blur()
      }else if(!mod&&e.key.startsWith('Arrow')){
        e.preventDefault()
        e.stopPropagation()
        const next=neighbor(e.currentTarget,e.key)
        next?.click()
        next?.scrollIntoView({block:'nearest',inline:'nearest'})
      }
    }
  }
}
