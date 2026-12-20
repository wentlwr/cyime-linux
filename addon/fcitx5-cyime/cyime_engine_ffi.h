#ifndef CYIME_ENGINE_FFI_H
#define CYIME_ENGINE_FFI_H
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif
typedef struct CyimeEngine CyimeEngine;
CyimeEngine *cyime_engine_new(const char *config_json, const char *schema);
void cyime_engine_preload(void);
void cyime_engine_free(CyimeEngine *engine);
char *cyime_engine_command_json(CyimeEngine *engine, const char *command_json);
char *cyime_engine_key_json(CyimeEngine *engine, const char *key_json);
char *cyime_engine_snapshot_json(CyimeEngine *engine);
char *cyime_engine_set_schema(CyimeEngine *engine, const char *schema);
char *cyime_engine_reload_config(CyimeEngine *engine, const char *config_json);
char *cyime_engine_stats_json(CyimeEngine *engine);
void cyime_string_free(char *s);
#ifdef __cplusplus
}
#endif
#endif
