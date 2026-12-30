// Compile the actual editing and subtitle modules with the same bundler as
// the Tauri UI. No Electron, model provider, native canvas or reference bundle.
import {build} from 'esbuild'
const bundle=await build({
  stdin:{contents:[
    'export * from "./packages/studio/model"',
    'export * from "./packages/studio/attributes"',
    'export * from "./packages/studio/regions"',
    'export * from "./packages/studio/overview"',
    'export {ids as uid} from "./packages/studio/model"',
    'export * from "./packages/studio/subtitles"',
    'export * from "./tests/native/validation"'
  ].join('\n'),resolveDir:process.cwd(),loader:'ts'},
  platform:'node',target:'node24',format:'esm',bundle:true,write:false
})
export default await import('data:text/javascript;base64,'+Buffer.from(bundle.outputFiles[0].contents).toString('base64'))
