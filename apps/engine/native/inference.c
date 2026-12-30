/* Small, versioned ABI boundary. These libraries are opened in a disposable
 * child only and may come from different upstream ORT distributions. */
#include <dlfcn.h>
#include <stdint.h>
#include <stdatomic.h>
#include <stddef.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <onnxruntime/onnxruntime_c_api.h>
#include <sherpa-onnx/c-api/c-api.h>

typedef struct {
  void *dll;
  const OrtApi *api;
  OrtEnv *env;
  OrtSessionOptions *opts;
  OrtSession *session;
  OrtMemoryInfo *cpu;
  OrtAllocator *allocator;
  char *output;
} Clip;

static int ok(Clip *c, OrtStatus *e){
  if (!e) return 1;
  fprintf(stderr,"ONNX Runtime: %.360s\n",c->api->GetErrorMessage(e));
  c->api->ReleaseStatus(e);
  return 0;
}
#define TRY(op) do{if(!ok(c,c->api->op))goto failed;}while(0)

void tang_clip_close(Clip *c){
  if(!c) return;
  if(c->output) c->allocator->Free(c->allocator, c->output);
  if(c->cpu) c->api->ReleaseMemoryInfo(c->cpu);
  if(c->session) c->api->ReleaseSession(c->session);
  if(c->opts) c->api->ReleaseSessionOptions(c->opts);
  if(c->env) c->api->ReleaseEnv(c->env);
  /* Avoid running process-global thread-local destructors after dlclose. */
  free(c);
}

Clip *tang_clip_open(const char *lib, const char *model, int gpu){
  Clip *c=calloc(1,sizeof(Clip));
  if(!c) return NULL;
  c->dll=dlopen(lib,RTLD_NOW | RTLD_LOCAL);
  if(!c->dll){fprintf(stderr,"ORT: %s\n",dlerror());goto failed;}
  const OrtApiBase *(*get)(void)=dlsym(c->dll,"OrtGetApiBase");
  if(!get || !(c->api=get()->GetApi(ORT_API_VERSION)))goto failed;
  TRY(CreateEnv(ORT_LOGGING_LEVEL_ERROR,"tang",&c->env));
  TRY(DisableTelemetryEvents(c->env));
  TRY(CreateSessionOptions(&c->opts));
  if(gpu) {
    OrtCUDAProviderOptionsV2 *options=NULL;
    TRY(CreateCUDAProviderOptions(&options));
    OrtStatus *status=c->api->SessionOptionsAppendExecutionProvider_CUDA_V2(c->opts,options);
    c->api->ReleaseCUDAProviderOptions(options);
    if(!ok(c,status))goto failed;
  }
  TRY(SetIntraOpNumThreads(c->opts,3));
  TRY(SetInterOpNumThreads(c->opts,1));
  TRY(DisableCpuMemArena(c->opts));
  TRY(SetSessionGraphOptimizationLevel(c->opts,ORT_ENABLE_ALL));
  TRY(CreateSession(c->env,model,c->opts,&c->session));
  TRY(CreateCpuMemoryInfo(OrtArenaAllocator,OrtMemTypeDefault,&c->cpu));
  TRY(GetAllocatorWithDefaultOptions(&c->allocator));
  TRY(SessionGetOutputName(c->session,0,c->allocator,&c->output));
  return c;
failed:
  tang_clip_close(c);
  return NULL;
}
int tang_clip_run(Clip *c, int n, const float *pixels, const int64_t *ids, const int64_t *attention, float *dest){
  const int64_t im_shape[]={n,3,224,224};
  const int64_t txt_shape[]={n,52};
  const char *names[]={pixels?"pixel_values":"input_ids","attention_mask"};
  OrtValue *args[]={NULL,NULL},*result=NULL;
  OrtTensorTypeAndShapeInfo *shape=NULL;
  ONNXTensorElementDataType typ;
  size_t total=0;
  float *data=NULL;
  int done=0;
  if(!c || n<=0 || n>12 || !dest) return 0;
  if(pixels){
    TRY(CreateTensorWithDataAsOrtValue(c->cpu,(void*)pixels,(size_t)n*3*224*224*sizeof(float),im_shape,4,
        ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT,&args[0]));
  }else{
    if(!ids||!attention) return 0;
    TRY(CreateTensorWithDataAsOrtValue(c->cpu,(void*)ids,n*52*sizeof(int64_t),txt_shape,2,
        ONNX_TENSOR_ELEMENT_DATA_TYPE_INT64,&args[0]));
    TRY(CreateTensorWithDataAsOrtValue(c->cpu,(void*)attention,n*52*sizeof(int64_t),txt_shape,2,
        ONNX_TENSOR_ELEMENT_DATA_TYPE_INT64,&args[1]));
  }
  TRY(Run(c->session,NULL,names,(const OrtValue *const *)args,pixels?1:2,(const char *const *)&c->output,1,&result));
  TRY(GetTensorTypeAndShape(result,&shape));
  TRY(GetTensorElementType(shape,&typ));
  TRY(GetTensorShapeElementCount(shape,&total));
  if(total!=(size_t)n*512 || typ!=ONNX_TENSOR_ELEMENT_DATA_TYPE_FLOAT) goto failed;
  TRY(GetTensorMutableData(result,(void**)&data));
  memcpy(dest,data,total*sizeof(float));
  done=1;
failed:
  if(shape)c->api->ReleaseTensorTypeAndShapeInfo(shape);
  if(result)c->api->ReleaseValue(result);
  for(int i=0;i<2;i++)if(args[i])c->api->ReleaseValue(args[i]);
  return done;
}

typedef struct {
  void *dll;
  const SherpaOnnxOfflineRecognizer *recognizer;
  __typeof__(&SherpaOnnxCreateOfflineRecognizer) create;
  __typeof__(&SherpaOnnxDestroyOfflineRecognizer) destroy;
  __typeof__(&SherpaOnnxCreateOfflineStream) stream;
  __typeof__(&SherpaOnnxDestroyOfflineStream) release;
  __typeof__(&SherpaOnnxAcceptWaveformOffline) accept;
  __typeof__(&SherpaOnnxDecodeOfflineStream) decode;
  __typeof__(&SherpaOnnxGetOfflineStreamResult) result;
  __typeof__(&SherpaOnnxDestroyOfflineRecognizerResult) clear;
} Voice;
void tang_voice_close(Voice *r){
  if(!r)return;
  if(r->recognizer)r->destroy(r->recognizer);
  free(r);
}
#define LOAD(op, name) do { r->op=dlsym(r->dll,"SherpaOnnx"#name); if(!r->op) goto failed; } while(0)
Voice *tang_voice_open(const char *lib,const char *model,const char *tokens,int gpu){
  Voice *r=calloc(1,sizeof(Voice));
  if(!r)return NULL;
  r->dll=dlopen(lib,RTLD_NOW | RTLD_LOCAL);
  if(!r->dll){fprintf(stderr,"SenseVoice: %s\n",dlerror());goto failed;}
  LOAD(create,CreateOfflineRecognizer);
  LOAD(destroy,DestroyOfflineRecognizer);
  LOAD(stream,CreateOfflineStream);
  LOAD(release,DestroyOfflineStream);
  LOAD(accept,AcceptWaveformOffline);
  LOAD(decode,DecodeOfflineStream);
  LOAD(result,GetOfflineStreamResult);
  LOAD(clear,DestroyOfflineRecognizerResult);
  SherpaOnnxOfflineRecognizerConfig cfg={0};
  cfg.feat_config.sample_rate=16000;
  cfg.feat_config.feature_dim=80;
  cfg.model_config.sense_voice.model=model;
  cfg.model_config.sense_voice.language="auto";
  cfg.model_config.sense_voice.use_itn=1;
  cfg.model_config.tokens=tokens;
  cfg.model_config.num_threads=3;
  cfg.model_config.provider=gpu?"cuda":"cpu";
  cfg.decoding_method="greedy_search";
  r->recognizer=r->create(&cfg);
  if(!r->recognizer)goto failed;
  return r;
failed:
  tang_voice_close(r);return NULL;
}
int tang_voice_decode(Voice *r,const float *samples,int n,char *text,int capacity,float *times,int cap){
  if(!r||n<=0||!samples)return -1;
  const SherpaOnnxOfflineStream *stream=r->stream(r->recognizer);
  if(!stream)return -1;
  r->accept(stream,16000,samples,n);
  r->decode(r->recognizer,stream);
  const SherpaOnnxOfflineRecognizerResult *res=r->result(stream);
  int k=-1;
  if(res && res->text && (int)strlen(res->text)<capacity && res->count<=cap && res->count>=0){
    strcpy(text,res->text);
    k=res->timestamps?res->count:0;
    if(k)memcpy(times,res->timestamps,(size_t)k*sizeof(float));
  }
  if(res)r->clear(res);
  r->release(stream);
  return k;
}

/* CUPTI 12 driver callbacks count actual cuLaunchKernel / cuLaunchKernelEx
 * submissions, including per-thread default streams. A provider can silently
 * partition everything onto CPU, so check launches around each decode/run. */
static _Atomic unsigned long long launches;
static void launched(void *user, int domain, unsigned id, const void *data){
  (void)user; (void)domain; (void)id;
  if (data && *(const int *)data==0) atomic_fetch_add(&launches,1);
}
unsigned long long tang_launches(void){return atomic_load(&launches);}
int tang_trace_cuda(void){
  void *lib=dlopen("libcupti.so.12",RTLD_NOW|RTLD_LOCAL);
  if(!lib)return 0;
  int (*subscribe)(void **, __typeof__(&launched), void *)=dlsym(lib,"cuptiSubscribe");
  int (*enable)(uint32_t,void *,int,uint32_t)=dlsym(lib,"cuptiEnableCallback");
  void *subscriber=NULL;
  if(!subscribe || !enable || subscribe(&subscriber, launched, NULL))return 0;
  unsigned ids[]={307,442,652,653};
  for(unsigned i=0;i<4;++i)if(enable(1,subscriber,1,ids[i]))return 0;
  return 1;
}
int tang_runtime_check(const char *lib, int gpu){
  void *s=dlopen(lib,RTLD_NOW|RTLD_LOCAL);
  if(!s||!dlsym(s,"SherpaOnnxCreateOfflineRecognizer"))return 0;
  if(!gpu)return 1;
  /* Let ORT install the provider host interface before loading the CUDA EP. */
  const OrtApiBase *(*get)(void)=dlsym(s,"OrtGetApiBase");
  const OrtApi *api=get?get()->GetApi(ORT_API_VERSION):NULL;
  if(!api || !dlopen("libcudnn.so.9",RTLD_NOW|RTLD_LOCAL))return 0;
  Clip *c=calloc(1,sizeof(Clip));
  if(!c)return 0;
  c->api=api;
  TRY(CreateEnv(ORT_LOGGING_LEVEL_ERROR,"probe",&c->env));
  TRY(CreateSessionOptions(&c->opts));
  OrtCUDAProviderOptionsV2 *options=NULL;
  TRY(CreateCUDAProviderOptions(&options));
  OrtStatus *status=api->SessionOptionsAppendExecutionProvider_CUDA_V2(c->opts,options);
  api->ReleaseCUDAProviderOptions(options);
  int ready=ok(c,status);
  tang_clip_close(c);
  return ready;
failed:
  tang_clip_close(c);
  return 0;
}

/* NVML v2 process memory, never the whole card's usage. */
#include <unistd.h>
typedef struct { unsigned pid; unsigned long long bytes; unsigned gi,ci; } ProcMem;
static void *gpu_handle;
static int (*list_gpu_procs)(void *,unsigned *,ProcMem *);
int tang_memory_init(const char *uuid){
  void *lib=dlopen("libnvidia-ml.so.1", RTLD_NOW|RTLD_LOCAL);
  if(!lib)return 0;
  int (*init)(void)=dlsym(lib,"nvmlInit_v2");
  int (*get)(const char *, void **)=dlsym(lib,"nvmlDeviceGetHandleByUUID");
  list_gpu_procs=dlsym(lib,"nvmlDeviceGetComputeRunningProcesses_v2");
  return init && get && list_gpu_procs && !init() && !get(uuid,&gpu_handle);
}
unsigned long long tang_gpu_bytes(void){
  ProcMem rows[128];
  unsigned n=128;
  if(list_gpu_procs(gpu_handle,&n,rows))return 0;
  for(unsigned i=0;i<n;++i)
    if(rows[i].pid==(unsigned)getpid() && rows[i].bytes!=UINT64_MAX)return rows[i].bytes;
  return 0;
}
