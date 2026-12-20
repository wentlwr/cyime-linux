#ifndef CYIME_LIBRIME_FFI_CC_
#define CYIME_LIBRIME_FFI_CC_

#include "cyime_rime_ffi.h"

#include <rime_api.h>

#include <cstdarg>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <mutex>
#include <string>

namespace {

std::mutex g_init_mutex;
bool g_initialized = false;
std::string g_user_data_dir;
std::string g_shared_data_dir;
std::string g_log_dir;
thread_local std::string g_last_error;

void SetError(const char* format, ...) {
  char buffer[512];
  va_list args;
  va_start(args, format);
  std::vsnprintf(buffer, sizeof(buffer), format, args);
  va_end(args);
  g_last_error = buffer;
}

void ClearError() {
  g_last_error.clear();
}

RimeApi* Api() {
  static RimeApi* api = rime_get_api();
  return api;
}

bool EnsureInitialized(const char* user_data_dir,
                       const char* shared_data_dir,
                       const char* log_dir) {
  std::lock_guard<std::mutex> lock(g_init_mutex);
  const char* user = user_data_dir ? user_data_dir : "";
  const char* shared = (shared_data_dir && *shared_data_dir) ? shared_data_dir : "";
  const char* logs = (log_dir && *log_dir) ? log_dir : "";
  if (g_initialized) {
    if (g_user_data_dir == user && g_shared_data_dir == shared && g_log_dir == logs) {
      return true;
    }
    SetError("librime: already initialized with different data directories");
    return false;
  }
  RimeApi* api = Api();
  if (!api || !api->setup || !api->initialize || !api->create_session) {
    SetError("librime: rime_get_api() does not expose the required entry points");
    return false;
  }
  RIME_STRUCT(RimeTraits, traits);
  traits.shared_data_dir = *shared ? shared : nullptr;
  traits.user_data_dir = *user ? user : nullptr;
  traits.distribution_name = "CyIME";
  traits.distribution_code_name = "cyime-linux";
  traits.distribution_version = "1.0.0";
  traits.app_name = "rime.cyime";
  traits.log_dir = *logs ? logs : nullptr;
  traits.min_log_level = 1;
  api->setup(&traits);
  api->initialize(&traits);
  g_user_data_dir = user;
  g_shared_data_dir = shared;
  g_log_dir = logs;
  g_initialized = true;
  return true;
}

void AppendEscaped(std::string& out, const char* text) {
  out.push_back('"');
  if (text) {
    for (const unsigned char* p = reinterpret_cast<const unsigned char*>(text);
         *p; ++p) {
      const unsigned char ch = *p;
      switch (ch) {
        case '"':
          out += "\\\"";
          break;
        case '\\':
          out += "\\\\";
          break;
        case '\b':
          out += "\\b";
          break;
        case '\f':
          out += "\\f";
          break;
        case '\n':
          out += "\\n";
          break;
        case '\r':
          out += "\\r";
          break;
        case '\t':
          out += "\\t";
          break;
        default:
          if (ch < 0x20) {
            char buffer[8];
            std::snprintf(buffer, sizeof(buffer), "\\u%04x", ch);
            out += buffer;
          } else {
            out.push_back(static_cast<char>(ch));
          }
      }
    }
  }
  out.push_back('"');
}

char* ToMallocString(const std::string& text) {
  char* copy = static_cast<char*>(std::malloc(text.size() + 1));
  if (!copy) {
    return nullptr;
  }
  std::memcpy(copy, text.data(), text.size());
  copy[text.size()] = '\0';
  return copy;
}

char* MakeErrorJson(const std::string& message) {
  std::string out = "{\"ok\":false,\"error\":";
  AppendEscaped(out, message.c_str());
  out.push_back('}');
  return ToMallocString(out);
}

}  // namespace

struct cyime_rime_session {
  RimeSessionId id = 0;
  std::string pending_commit;
  std::string schema_id;
};

namespace {

// Drains any unread commit text into `session->pending_commit`.
void CollectCommit(cyime_rime_session* session) {
  RimeApi* api = Api();
  if (!api || !api->get_commit) {
    return;
  }
  RIME_STRUCT(RimeCommit, commit);
  if (api->get_commit(session->id, &commit)) {
    if (commit.text) {
      session->pending_commit += commit.text;
    }
    if (api->free_commit) {
      api->free_commit(&commit);
    }
  }
}

std::string BuildSnapshotJson(cyime_rime_session* session,
                              const std::string& commit,
                              bool take_commit) {
  RimeApi* api = Api();
  std::string schema_id = session->schema_id;
  std::string schema_name;
  bool composing = false;
  std::string preedit;

  RIME_STRUCT(RimeStatus, status);
  if (api && api->get_status && api->get_status(session->id, &status)) {
    if (status.schema_id && *status.schema_id) {
      schema_id = status.schema_id;
    }
    if (status.schema_name) {
      schema_name = status.schema_name;
    }
    composing = status.is_composing != False;
    if (api->free_status) {
      api->free_status(&status);
    }
  }

  std::string input;
  if (api && api->get_input) {
    const char* raw = api->get_input(session->id);
    if (raw) {
      input = raw;
    }
  }

  std::string candidates_json;
  RIME_STRUCT(RimeContext, context);
  if (api && api->get_context && api->get_context(session->id, &context)) {
    if (context.composition.preedit) {
      preedit = context.composition.preedit;
    }
    if (api->free_context) {
      api->free_context(&context);
    }
  }

  if (api && api->candidate_list_begin && api->candidate_list_next &&
      api->candidate_list_end) {
    RimeCandidateListIterator iterator = {};
    if (api->candidate_list_begin(session->id, &iterator)) {
      size_t count = 0;
      const size_t kMaxCandidates = 1024;
      while (count < kMaxCandidates && api->candidate_list_next(&iterator)) {
        if (!candidates_json.empty()) {
          candidates_json.push_back(',');
        }
        candidates_json += "{\"text\":";
        AppendEscaped(candidates_json, iterator.candidate.text);
        candidates_json += ",\"comment\":";
        AppendEscaped(candidates_json, iterator.candidate.comment);
        candidates_json.push_back('}');
        ++count;
      }
      api->candidate_list_end(&iterator);
    }
  }

  std::string out;
  out.reserve(256 + candidates_json.size());
  out += "{\"ok\":true,\"schema_id\":";
  AppendEscaped(out, schema_id.c_str());
  out += ",\"schema_name\":";
  AppendEscaped(out, schema_name.c_str());
  out += ",\"input\":";
  AppendEscaped(out, input.c_str());
  out += ",\"preedit\":";
  AppendEscaped(out, preedit.c_str());
  out += composing ? ",\"composing\":true" : ",\"composing\":false";
  out += ",\"commit\":";
  AppendEscaped(out, commit.c_str());
  out += ",\"candidates\":[";
  out += candidates_json;
  out += "]}";

  if (take_commit) {
    session->pending_commit.clear();
  }
  return out;
}

char* SnapshotWithCommit(cyime_rime_session* session, const std::string& commit) {
  return ToMallocString(BuildSnapshotJson(session, commit, true));
}

char* SnapshotFromPending(cyime_rime_session* session) {
  return ToMallocString(BuildSnapshotJson(session, session->pending_commit, false));
}

int FailWithJson(char** snapshot_json, const std::string& message) {
  SetError("%s", message.c_str());
  if (snapshot_json) {
    *snapshot_json = MakeErrorJson(message);
  }
  return -1;
}

}  // namespace

extern "C" {

cyime_rime_session* cyime_rime_session_create(const char* user_data_dir,
                                              const char* shared_data_dir,
                                              const char* log_dir,
                                              const char* schema_id) {
  try {
    ClearError();
    if (!user_data_dir || !*user_data_dir) {
      SetError("librime: user_data_dir is required");
      return nullptr;
    }
    if (!EnsureInitialized(user_data_dir, shared_data_dir, log_dir)) {
      return nullptr;
    }
    RimeApi* api = Api();
    if (!api || !api->create_session) {
      SetError("librime: create_session is unavailable");
      return nullptr;
    }
    auto* session = new cyime_rime_session();
    session->id = api->create_session();
    if (!session->id) {
      SetError("librime: create_session failed");
      delete session;
      return nullptr;
    }
    if (schema_id && *schema_id) {
      if (!api->select_schema || !api->select_schema(session->id, schema_id)) {
        SetError("librime: select_schema('%s') failed", schema_id);
        if (api->destroy_session) {
          api->destroy_session(session->id);
        }
        delete session;
        return nullptr;
      }
      session->schema_id = schema_id;
    }
    ClearError();
    return session;
  } catch (...) {
    SetError("librime: exception while creating session");
    return nullptr;
  }
}

void cyime_rime_session_destroy(cyime_rime_session* session) {
  if (!session) {
    return;
  }
  try {
    RimeApi* api = Api();
    if (api && api->destroy_session) {
      api->destroy_session(session->id);
    }
  } catch (...) {
  }
  delete session;
}

int cyime_rime_session_process_key(cyime_rime_session* session,
                                   int keyval,
                                   int modifiers,
                                   char** snapshot_json) {
  if (snapshot_json) {
    *snapshot_json = nullptr;
  }
  try {
    ClearError();
    if (!session) {
      return FailWithJson(snapshot_json, "librime: null session");
    }
    RimeApi* api = Api();
    if (!api || !api->process_key) {
      return FailWithJson(snapshot_json, "librime: process_key is unavailable");
    }
    const Bool accepted = api->process_key(session->id, keyval, modifiers);
    CollectCommit(session);
    std::string commit;
    commit.swap(session->pending_commit);
    if (snapshot_json) {
      *snapshot_json = SnapshotWithCommit(session, commit);
      if (!*snapshot_json) {
        return FailWithJson(snapshot_json,
                            "librime: out of memory building snapshot");
      }
    }
    return accepted ? 1 : 0;
  } catch (...) {
    return FailWithJson(snapshot_json, "librime: exception in process_key");
  }
}

int cyime_rime_session_select_candidate(cyime_rime_session* session,
                                        unsigned int index,
                                        int commit_on_select,
                                        char** snapshot_json) {
  if (snapshot_json) {
    *snapshot_json = nullptr;
  }
  try {
    ClearError();
    if (!session) {
      return FailWithJson(snapshot_json, "librime: null session");
    }
    RimeApi* api = Api();
    if (!api || !api->select_candidate) {
      return FailWithJson(snapshot_json,
                          "librime: select_candidate is unavailable");
    }
    if (!api->select_candidate(session->id, index)) {
      char message[128];
      std::snprintf(message, sizeof(message),
                    "librime: select_candidate(%u) failed", index);
      return FailWithJson(snapshot_json, message);
    }
    CollectCommit(session);
    if (commit_on_select && session->pending_commit.empty() &&
        api->commit_composition) {
      api->commit_composition(session->id);
      CollectCommit(session);
    }
    std::string commit;
    commit.swap(session->pending_commit);
    if (snapshot_json) {
      *snapshot_json = SnapshotWithCommit(session, commit);
      if (!*snapshot_json) {
        return FailWithJson(snapshot_json,
                            "librime: out of memory building snapshot");
      }
    }
    return 0;
  } catch (...) {
    return FailWithJson(snapshot_json,
                        "librime: exception in select_candidate");
  }
}

int cyime_rime_session_delete_candidate(cyime_rime_session* session,
                                        unsigned int index,
                                        char** snapshot_json) {
  if (snapshot_json) {
    *snapshot_json = nullptr;
  }
  try {
    ClearError();
    if (!session) {
      return FailWithJson(snapshot_json, "librime: null session");
    }
    RimeApi* api = Api();
    if (!api || !api->delete_candidate) {
      return FailWithJson(snapshot_json,
                          "librime: delete_candidate is unavailable");
    }
    if (!api->delete_candidate(session->id, index)) {
      char message[128];
      std::snprintf(message, sizeof(message),
                    "librime: delete_candidate(%u) failed", index);
      return FailWithJson(snapshot_json, message);
    }
    CollectCommit(session);
    std::string commit;
    commit.swap(session->pending_commit);
    if (snapshot_json) {
      *snapshot_json = SnapshotWithCommit(session, commit);
      if (!*snapshot_json) {
        return FailWithJson(snapshot_json,
                            "librime: out of memory building snapshot");
      }
    }
    return 0;
  } catch (...) {
    return FailWithJson(snapshot_json,
                        "librime: exception in delete_candidate");
  }
}

int cyime_rime_session_commit(cyime_rime_session* session, char** snapshot_json) {
  if (snapshot_json) {
    *snapshot_json = nullptr;
  }
  try {
    ClearError();
    if (!session) {
      return FailWithJson(snapshot_json, "librime: null session");
    }
    RimeApi* api = Api();
    if (!api || !api->commit_composition) {
      return FailWithJson(snapshot_json,
                          "librime: commit_composition is unavailable");
    }
    api->commit_composition(session->id);
    CollectCommit(session);
    std::string commit;
    commit.swap(session->pending_commit);
    if (snapshot_json) {
      *snapshot_json = SnapshotWithCommit(session, commit);
      if (!*snapshot_json) {
        return FailWithJson(snapshot_json,
                            "librime: out of memory building snapshot");
      }
    }
    return 0;
  } catch (...) {
    return FailWithJson(snapshot_json, "librime: exception in commit");
  }
}

int cyime_rime_session_clear(cyime_rime_session* session, char** snapshot_json) {
  if (snapshot_json) {
    *snapshot_json = nullptr;
  }
  try {
    ClearError();
    if (!session) {
      return FailWithJson(snapshot_json, "librime: null session");
    }
    RimeApi* api = Api();
    if (!api || !api->clear_composition) {
      return FailWithJson(snapshot_json,
                          "librime: clear_composition is unavailable");
    }
    api->clear_composition(session->id);
    session->pending_commit.clear();
    if (snapshot_json) {
      *snapshot_json = SnapshotWithCommit(session, "");
      if (!*snapshot_json) {
        return FailWithJson(snapshot_json,
                            "librime: out of memory building snapshot");
      }
    }
    return 0;
  } catch (...) {
    return FailWithJson(snapshot_json, "librime: exception in clear");
  }
}

int cyime_rime_session_select_schema(cyime_rime_session* session,
                                     const char* schema_id) {
  try {
    ClearError();
    if (!session || !schema_id || !*schema_id) {
      SetError("librime: schema_id is required");
      return -1;
    }
    RimeApi* api = Api();
    if (!api || !api->select_schema) {
      SetError("librime: select_schema is unavailable");
      return -1;
    }
    if (!api->select_schema(session->id, schema_id)) {
      SetError("librime: select_schema('%s') failed", schema_id);
      return -1;
    }
    session->schema_id = schema_id;
    return 0;
  } catch (...) {
    SetError("librime: exception in select_schema");
    return -1;
  }
}

int cyime_rime_session_set_option(cyime_rime_session* session,
                                  const char* name,
                                  int value) {
  try {
    ClearError();
    if (!session || !name || !*name) {
      SetError("librime: option name is required");
      return -1;
    }
    RimeApi* api = Api();
    if (!api || !api->set_option) {
      SetError("librime: set_option is unavailable");
      return -1;
    }
    api->set_option(session->id, name, value ? True : False);
    return 0;
  } catch (...) {
    SetError("librime: exception in set_option");
    return -1;
  }
}

char* cyime_rime_session_snapshot(cyime_rime_session* session) {
  if (!session) {
    return MakeErrorJson("librime: null session");
  }
  try {
    return SnapshotFromPending(session);
  } catch (...) {
    return MakeErrorJson("librime: exception in snapshot");
  }
}

void cyime_rime_string_free(char* text) {
  std::free(text);
}

const char* cyime_rime_last_error(void) {
  return g_last_error.c_str();
}

const char* cyime_rime_version(void) {
  RimeApi* api = Api();
  if (api && api->get_version) {
    const char* version = api->get_version();
    if (version) {
      return version;
    }
  }
  return "unknown";
}

}  // extern "C"

#endif  // CYIME_LIBRIME_FFI_CC_
