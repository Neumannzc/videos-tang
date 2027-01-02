// Use each product's actual library controls. Measure from the click/input
// until a test card with the right number is painted on the Xvfb screen.
async(key,ms)=>{
  const wait=async selector=>{
    for(let n=0;n<150;n++){
      const el=document.querySelector(selector)
      if(el)return el
      await new Promise(ok=>setTimeout(ok,8))
    }
    throw Error(selector+' unavailable in '+document.body.innerText.slice(-220))
  }
  if(!document.querySelector('.library-frame')){
    document.querySelector('[data-app=library]').click()
    await wait('.open-asset')
    await new Promise(ok=>setTimeout(ok,400))
  }
  let when
  if(ms<0){
    const back=document.querySelector('.detail-top button')
    if(back){back.click();await wait('.open-asset')}
    const button=await wait('.open-asset[title="'+key+'"]')
    when=Date.now()
    button.click()
    if(button.isConnected)button.dispatchEvent(new MouseEvent('dblclick',{bubbles:true,detail:2}))
    await wait('.detail-media video')
  }else{
    const timeline=document.querySelector('.source-position')
    const el=document.querySelector('.detail-media video')
    when=Date.now()
    if(timeline){
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,'value').set.call(timeline,ms)
      timeline.dispatchEvent(new Event('input',{bubbles:true}))
    }else el.currentTime=ms/1000
  }
  const el=window.fixtureCard=document.querySelector('.detail-media video')
  const r=el.getBoundingClientRect(),ratio=key==='rotate'?9/16:16/9
  const w=Math.min(r.width,r.height*ratio),h=w/ratio
  const scale=devicePixelRatio
  return [when, Math.round((screenX+r.x+(r.width-w)/2)*scale),Math.round((screenY+r.y+(r.height-h)/2)*scale),Math.round(w*scale),Math.round(h*scale)]
}
