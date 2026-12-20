/* CyIME Linux core C ABI (v1, JSON in / JSON out).
 * Implemented by crate `cyime-core` (staticlib); consumed by addon/fcitx5-cyime and tools.
 * All char* returns are UTF-8 JSON owned by the caller and released with cyime_string_free().
 * NULL return means an internal error. Panics never cross this boundary.
 */
#ifndef CYIME_CORE_H
#define CYIME_CORE_H

#include <stdint.h>
#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef struct CyimeEngine CyimeEngine;

/* ABI/protocol version of this header. Expected value: 3. */
uint32_t cyime_abi_version(void);

/* Creates an engine. config_json: serde Config JSON (use "{}" for defaults); may be NULL.
 * Returns NULL on failure (bad JSON / backend init error). */
CyimeEngine *cyime_engine_new(const char *config_json);

/* Frees the engine. NULL is a no-op. */
void cyime_engine_free(CyimeEngine *engine);

/* Current snapshot as JSON (EngineSnapshot). */
char *cyime_engine_snapshot_json(CyimeEngine *engine);

/* Applies one UiCommand JSON (`command_json`, e.g. {"type":"key","code":"n","mods":[]}).
 * `revision` is the snapshot revision the UI observed; stale commands return
 * {"accepted":false,...} without mutating state. Returns EngineReply JSON. */
char *cyime_engine_apply_json(CyimeEngine *engine, uint64_t revision, const char *command_json);

/* JSON command without revision check, equivalent to revision == current snapshot revision. */
char *cyime_engine_apply_current_json(CyimeEngine *engine, const char *command_json);

/* Replaces the config (validated). Returns {"ok":true,"snapshot":{...}} or {"ok":false,"error":"..."}. */
char *cyime_engine_set_config_json(CyimeEngine *engine, const char *config_json);

/* Switches active Rime schema. Returns EngineReply JSON. */
char *cyime_engine_switch_schema(CyimeEngine *engine, uint64_t revision, const char *schema_id);

/* Delivers an async result (speech final, association). Returns EngineReply JSON. */
char *cyime_engine_apply_async_json(CyimeEngine *engine, const char *result_json);

/* Resets the active input context (focus lost / IC deactivated). Returns EngineReply JSON. */
char *cyime_engine_deactivate(CyimeEngine *engine);

/* Releases any char* returned by this library. */
void cyime_string_free(char *s);

/* Human-readable backend name for diagnostics ("mock" or "rime"). */
char *cyime_engine_backend_name(CyimeEngine *engine);

#ifdef __cplusplus
}
#endif
#endif /* CYIME_CORE_H */
