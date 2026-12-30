/* Dynamic OpenCL dispatch keeps the headless CPU build independent of the
 * platform ICD. Driver creation and shader compilation run in the child. */
#include <stdint.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#include <dlfcn.h>
#define CL_TARGET_OPENCL_VERSION 120
#if __has_include(<CL/cl.h>)
#include <CL/cl.h>
#define FUNCTIONS(X) \
 X(GetPlatformIDs) X(GetDeviceIDs) X(GetDeviceInfo) X(CreateContext) \
 X(CreateCommandQueue) X(CreateProgramWithSource) X(BuildProgram) X(CreateKernel) \
 X(CreateBuffer) X(SetKernelArg) X(EnqueueWriteBuffer) X(EnqueueNDRangeKernel) \
 X(EnqueueReadBuffer) X(ReleaseMemObject) X(ReleaseKernel) X(ReleaseProgram) \
 X(ReleaseCommandQueue) X(ReleaseContext)
typedef struct {
  void *driver;
#define FIELD(name) __typeof__(&cl##name) name;
  FUNCTIONS(FIELD)
#undef FIELD
  cl_context context;
  cl_command_queue queue;
  cl_program program;
  cl_kernel kernel;
  cl_mem in,base,coeff,out;
  size_t size;
} Effects;
static const char *shader=
"__kernel void grade(__global const uchar4 *src, __global const uchar4 *base,"
" __global const float *m, __global uchar4 *dst, int over){"
" size_t k=get_global_id(0); float4 p=convert_float4(src[k]);"
" float3 rgb=p.zyx;"
" float3 q=(float3)(dot(rgb,vload3(0,m)),dot(rgb,vload3(1,m)),dot(rgb,vload3(2,m)))+m[9];"
" q=clamp(q,0.f,255.f);"
" float l=dot(q,(float3)(0.213f,0.715f,0.072f))/255.f;"
" float bias=(1.f-l)*(1.f-l)*m[10]+l*l*m[11];"
" q=clamp(q+bias+(float3)(m[12],0.f,-m[12]),0.f,255.f);"
" float a=p.w*m[13]/255.f;"
" float3 result=q.zyx*a;"
" if(over) result+=convert_float3(base[k].xyz)*(1.f-a);"
" dst[k]=convert_uchar4_sat_rte((float4)(result,over?255.f:a*255.f));"
"}";
static void buffers(Effects *e){
  if(e->in)e->ReleaseMemObject(e->in);
  if(e->base)e->ReleaseMemObject(e->base);
  if(e->out)e->ReleaseMemObject(e->out);
  e->in=e->base=e->out=NULL;e->size=0;
}
void tang_effect_close(Effects *e){
  if(!e)return;
  buffers(e);
  if(e->coeff)e->ReleaseMemObject(e->coeff);
  if(e->kernel)e->ReleaseKernel(e->kernel);
  if(e->program)e->ReleaseProgram(e->program);
  if(e->queue)e->ReleaseCommandQueue(e->queue);
  if(e->context)e->ReleaseContext(e->context);
  free(e);
}
Effects *tang_effect_open(char *name,int len){
  Effects *e=calloc(1,sizeof(Effects));
  if(!e)return NULL;
  e->driver=dlopen("libOpenCL.so.1",RTLD_NOW|RTLD_LOCAL);
  if(!e->driver)goto fail;
#define LOAD(name) if(!(e->name=dlsym(e->driver,"cl"#name)))goto fail;
  FUNCTIONS(LOAD)
#undef LOAD
  cl_uint count=0;
  cl_platform_id platforms[10]={0};
  if(e->GetPlatformIDs(10,platforms,&count))goto fail;
  cl_device_id device=NULL;
  for(unsigned n=0;n<count&&n<10;n++){
    if(e->GetDeviceIDs(platforms[n],CL_DEVICE_TYPE_GPU,1,&device,NULL)==CL_SUCCESS)break;
  }
  if(!device)goto fail;
  if(e->GetDeviceInfo(device,CL_DEVICE_NAME,len,name,NULL))goto fail;
  e->context=e->CreateContext(NULL,1,&device,NULL,NULL,NULL);
  if(!e->context)goto fail;
  e->queue=e->CreateCommandQueue(e->context,device,0,NULL);
  if(!e->queue)goto fail;
  e->program=e->CreateProgramWithSource(e->context,1,&shader,NULL,NULL);
  if(!e->program||e->BuildProgram(e->program,1,&device,"-cl-std=CL1.2",NULL,NULL))goto fail;
  e->kernel=e->CreateKernel(e->program,"grade",NULL);
  if(!e->kernel)goto fail;
  e->coeff=e->CreateBuffer(e->context,CL_MEM_READ_ONLY,14*sizeof(float),NULL,NULL);
  if(!e->coeff)goto fail;
  return e;
fail:
  tang_effect_close(e);return NULL;
}
int tang_effect_run(Effects *e,const uint8_t *src,const uint8_t *base,uint8_t *out,
                    const float *matrix,size_t count){
  size_t size=count*4;
  if(!e||!src||!out||!matrix||!count)return 0;
  if(e->size<size){
    buffers(e);
    e->in=e->CreateBuffer(e->context,CL_MEM_READ_ONLY,size,NULL,NULL);
    e->base=e->CreateBuffer(e->context,CL_MEM_READ_ONLY,size,NULL,NULL);
    e->out=e->CreateBuffer(e->context,CL_MEM_WRITE_ONLY,size,NULL,NULL);
    if(!e->in||!e->base||!e->out)return 0;
    e->size=size;
  }
  if(e->EnqueueWriteBuffer(e->queue,e->in,CL_TRUE,0,size,src,0,NULL,NULL))return 0;
  if(base&&e->EnqueueWriteBuffer(e->queue,e->base,CL_TRUE,0,size,base,0,NULL,NULL))return 0;
  if(e->EnqueueWriteBuffer(e->queue,e->coeff,CL_TRUE,0,14*sizeof(float),matrix,0,NULL,NULL))return 0;
  cl_mem args[]={e->in,e->base,e->coeff,e->out};
  for(int n=0;n<4;n++)if(e->SetKernelArg(e->kernel,n,sizeof(cl_mem),args+n))return 0;
  int over=(base!=NULL);
  if(e->SetKernelArg(e->kernel,4,sizeof(int),&over))return 0;
  if(e->EnqueueNDRangeKernel(e->queue,e->kernel,1,NULL,&count,NULL,0,NULL,NULL))return 0;
  return e->EnqueueReadBuffer(e->queue,e->out,CL_TRUE,0,size,out,0,NULL,NULL)==CL_SUCCESS;
}
#else
void *tang_effect_open(char *name,int len){return NULL;}
void tang_effect_close(void *handle){}
int tang_effect_run(void *handle,const uint8_t *src,const uint8_t *base,uint8_t *out,const float *matrix,size_t count){return 0;}
#endif
