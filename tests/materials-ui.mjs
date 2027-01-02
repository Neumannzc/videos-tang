// Exercise the standalone pages with no real HTTP service or media requests.
import assert from 'node:assert/strict'
import {existsSync} from 'node:fs'
import {fileURLToPath} from 'node:url'
import {chromium} from 'playwright'

const download='http://127.0.0.1:18766'
const library='http://127.0.0.1:18765'
const browser=await chromium.launch({executablePath:process.env.TANG_CHROMIUM||
  ['/usr/bin/google-chrome','/usr/bin/chromium'].find(existsSync)})
try{
  const page=await browser.newPage({serviceWorkers:'block'})
  const errors=[],submissions=[]
  let connected=true,stage='idle',statusReady=true,otherBusy=false,switched=false,job
  const opened=[]
  const catalog=[1,2].map(page=>({
    key:'BV0000000001:'+page,bvid:'BV0000000001',page,topic:'色卡',saved:'2026-01-01',
    title:'试片 '+page,seconds:3,width:640,height:360,path:'视频/p'+page+'.mp4',
    comments:page===1?[]:[{id:'1',text:'颜色鲜艳',name:'测试',likes:3,replies:0}]
  }))
  page.setDefaultTimeout(5000)
  page.on('pageerror',error=>errors.push(error.message))
  await page.route('**/*',route=>{
    const request=route.request()
    const {origin,pathname}=new URL(request.url())
    if(![download,library].includes(origin))return route.abort()
    if(pathname.startsWith('/api/')){
      if(!connected||(!statusReady&&pathname==='/api/status'))return route.abort()
      if(request.headers()['x-tang-client']!=='web')return route.fulfill({status:403,json:{}})
      if(pathname==='/api/config')return route.fulfill({json:{folder:'/tmp/目标',sites:['B站'],topics:['色卡']}})
      if(pathname==='/api/inspect')return route.fulfill({json:{site:'B站',library:true,key:'BV0000000001',page:2}})
      if(pathname==='/api/download'){
        if(otherBusy)return route.fulfill({status:409,json:{status:'running',message:'已有下载任务，本次未提交。'}})
        submissions.push(request.postDataJSON())
        job='job-'+submissions.length
        stage='done'
        return route.fulfill({status:202,json:{status:'running',stage:'准备下载',job}})
      }
      if(pathname==='/api/open'){
        opened.push(request.postDataJSON())
        return route.fulfill({json:{}})
      }
      if(pathname==='/api/status')return route.fulfill({json:stage==='idle'?{status:'idle'}:
        {status:stage,job:switched?'other':job,path:'/tmp/目标/试片.mp4',site:'B站',
          warning:submissions.at(-1)?.topic?'入库已保存，页面更新失败':undefined}})
      return route.abort()
    }
    if(pathname==='/assets/videos.js')return route.fulfill({contentType:'text/javascript',body:'const catalog='+JSON.stringify(catalog)})
    if(pathname==='/assets/notes.js')return route.fulfill({contentType:'text/javascript',body:'const extras={}'})
    if(pathname!=='/'&&!/^\/(?:assets|shared)\/[a-z-]+\.(?:css|js|svg)$/.test(pathname))return route.abort()
    const directory=origin===download?'dowloud-materials':'bilibili-materials'
    const file=pathname==='/'?'/index.html':pathname
    const name=file.startsWith('/shared/')?file.slice(1):directory+file
    return route.fulfill({path:fileURLToPath(new URL('../'+name,import.meta.url))})
  })
  await page.goto(download)
  await page.waitForSelector('#link:enabled')
  assert.equal(await page.isVisible('#offline'),false,'已连接时仍显示离线提示')
  assert.equal(await page.isVisible('#support'),true)
  connected=false
  await page.reload()
  await page.waitForSelector('#offline')
  assert(await page.isDisabled('#link'))
  connected=true
  statusReady=false
  const statusFailed=page.waitForEvent('requestfailed',req=>req.url().endsWith('/api/status'))
  await page.click('#retry')
  await statusFailed
  await page.waitForSelector('#offline')
  assert(!await page.isVisible('#support'))
  statusReady=true
  await page.click('#retry')
  await page.waitForSelector('#link:enabled')
  assert.equal(await page.isVisible('#offline'),false)
  await page.fill('#link','BV0000000001:2')
  await page.waitForSelector('#library')
  assert.match(await page.innerText('#hint'),/第 2 P/)
  await page.check('#mode')
  assert(await page.isDisabled('#folder'))
  await page.fill('#topic','色卡')
  await page.click('#submit')
  await page.waitForSelector('#result[data-kind=done]')
  assert.deepEqual(submissions,[{link:'BV0000000001:2',topic:'色卡'}])
  assert.match(await page.innerText('#message'),/已保存.*页面更新失败/)
  assert(await page.isVisible('#open'))
  await page.uncheck('#mode')
  await page.click('#submit')
  await page.waitForSelector('#result[data-kind=done]')
  assert.deepEqual(submissions[1],{link:'BV0000000001:2',folder:'/tmp/目标'})
  assert.doesNotMatch(await page.innerText('#message'),/页面更新失败/)
  // A second tab can start another task between any two requests.
  otherBusy=true
  await page.fill('#folder','/tmp/本次未提交')
  await page.click('#submit')
  await page.waitForSelector('#result[data-kind=error]')
  assert.match(await page.innerText('#message'),/未提交/)
  assert.equal(await page.isVisible('#open'),false)
  assert.equal(await page.evaluate(()=>localStorage.getItem('tang.download.folder')),'/tmp/目标')
  otherBusy=false
  switched=true
  await page.click('#submit')
  await page.waitForSelector('#result[data-kind=error]')
  assert.match(await page.innerText('#message'),/任务已切换/)
  assert.equal(await page.innerText('#file'),'')
  assert.equal(await page.isVisible('#open'),false)
  switched=false
  await page.click('#submit')
  await page.waitForSelector('#result[data-kind=done]')
  const openedFolder=page.waitForResponse(r=>r.url().endsWith('/api/open'))
  await page.click('#open')
  await openedFolder
  assert.deepEqual(opened,[{job}])
  await page.goto(library)
  assert.equal(await page.innerText('#listCount'),'2')
  await page.click('#searchOpen')
  await page.fill('#query','鲜艳')
  await page.click('#results .video-row')
  assert.match(await page.innerText('#title'),/试片 2/)
  assert.match(await page.innerText('#comments'),/颜色鲜艳/)
  await page.click('#save')
  await page.reload()
  await page.click('#savedOpen')
  assert.equal(await page.locator('#results .video-row').count(),1)
  catalog.length=0
  await page.reload()
  assert(await page.isVisible('#emptyLibrary'))
  assert.deepEqual(errors,[])
  console.log('独立下载器与素材库通过连接、重试、分 P、目录、分类、跨标签任务、搜索、收藏和空库检查')
}finally{
  await browser.close()
}
