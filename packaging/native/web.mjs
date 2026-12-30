import {build} from 'esbuild'
import {cpSync,mkdirSync,readFileSync,writeFileSync,copyFileSync} from 'node:fs'
const web='apps/desktop/web'
mkdirSync(web,{recursive:true})
cpSync('apps/desktop/assets/providers',web+'/providers',{recursive:true})
await build({
  entryPoints:['apps/desktop/renderer/main.tsx'],outfile:web+'/ui.js',
  external:['wallpaper.svg'],bundle:true,minify:true,format:'iife',platform:'browser',
  jsx:'automatic',target:['safari17'],define:{'process.env.NODE_ENV':'"production"'}
})
for(const file of ['wallpaper.svg','icon.png'])copyFileSync('apps/desktop/assets/'+file,web+'/'+file)
const html=readFileSync('apps/desktop/renderer/index.html','utf8').replace('<script defer src="ui.js">','<script src="native.js"></script>\n  <script defer src="ui.js">')
writeFileSync(web+'/index.html',html)
await build({entryPoints:['apps/desktop/native.js'],outfile:web+'/native.js',bundle:true,minify:true,
  platform:'browser',format:'iife',target:['safari17']})
copyFileSync('apps/desktop/renderer/studio/voice-input.js',web+'/voice-input.js')
