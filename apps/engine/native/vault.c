#include <libsecret/secret.h>

static const SecretSchema schema = {
  .name="io.tang.video.Secret",
  .flags=SECRET_SCHEMA_NONE,
  .attributes={{"slot",SECRET_SCHEMA_ATTRIBUTE_STRING},{NULL,0}}
};
int tang_secret_ready(void){
  GError *err=NULL;
  SecretService *s=secret_service_get_sync(SECRET_SERVICE_OPEN_SESSION,NULL,&err);
  if(err) g_error_free(err);
  if(!s) return 0;
  g_object_unref(s);
  return 1;
}
char *tang_secret_get(const char *key){
  GError *err=NULL;
  char *v=secret_password_lookup_sync(&schema,NULL,&err,"slot",key,NULL);
  if(err) g_error_free(err);
  return v;
}
void tang_secret_free(char *v){secret_password_free(v);}
int tang_secret_save(const char *key,const char *value){
  GError *err=NULL;
  int ok=value?
    secret_password_store_sync(&schema,SECRET_COLLECTION_DEFAULT,"棠剪",value,NULL,&err,"slot",key,NULL):
    secret_password_clear_sync(&schema,NULL,&err,"slot",key,NULL);
  if(err){g_error_free(err);return 0;}
  return ok||!value;
}
