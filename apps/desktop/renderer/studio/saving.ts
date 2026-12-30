// Single editor window. Always drain the latest revision before disposing its state.
const guards=new Set<()=>Promise<boolean>>()
export function beforeLeaving(guard:()=>Promise<boolean>){
  guards.add(guard)
  return ()=>{guards.delete(guard)}
}
export async function flushStudio(){
  const results=await Promise.all(Array.from(guards,g=>g().catch(()=>false)))
  return results.every(Boolean)
}
export const unsaved='工程或录音尚未保存。可以返回剪辑，完成录音、重试保存或另存工程副本。继续会丢失未保存的内容。'
