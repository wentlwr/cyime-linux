#ifndef CYIME_RIME_FFI_H_
#define CYIME_RIME_FFI_H_

#include <stddef.h>

#ifdef __cplusplus
extern "C" {
#endif

// Minimal C wrapper over librime's `rime_get_api()` session workflow. Snapshot
// documents are malloc'd UTF-8 JSON; release them with cyime_rime_string_free.
typedef struct cyime_rime_session cyime_rime_session;

cyime_rime_session* cyime_rime_session_create(const char* user_data_dir,
                                              const char* shared_data_dir,
                                              const char* log_dir,
                                              const char* schema_id);
void cyime_rime_session_destroy(cyime_rime_session* session);

// Returns 1 when the key was consumed, 0 when not, -1 on error.
int cyime_rime_session_process_key(cyime_rime_session* session,
                                   int keyval,
                                   int modifiers,
                                   char** snapshot_json);
// Returns 0 on success, -1 on error.
int cyime_rime_session_select_candidate(cyime_rime_session* session,
                                        unsigned int index,
                                        int commit_on_select,
                                        char** snapshot_json);
int cyime_rime_session_delete_candidate(cyime_rime_session* session,
                                        unsigned int index,
                                        char** snapshot_json);
int cyime_rime_session_commit(cyime_rime_session* session, char** snapshot_json);
int cyime_rime_session_clear(cyime_rime_session* session, char** snapshot_json);
int cyime_rime_session_select_schema(cyime_rime_session* session,
                                     const char* schema_id);
int cyime_rime_session_set_option(cyime_rime_session* session,
                                  const char* name,
                                  int value);
char* cyime_rime_session_snapshot(cyime_rime_session* session);

void cyime_rime_string_free(char* text);
const char* cyime_rime_last_error(void);
const char* cyime_rime_version(void);

#ifdef __cplusplus
}
#endif

#endif  // CYIME_RIME_FFI_H_
