#include "json.h"

#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstdint>

namespace cyime::json {

Value Value::Bool(bool value) {
  Value v;
  v.type = Type::Bool;
  v.boolean = value;
  return v;
}

Value Value::Number(double value) {
  Value v;
  v.type = Type::Number;
  v.number = value;
  return v;
}

Value Value::String(std::string value) {
  Value v;
  v.type = Type::String;
  v.string = std::move(value);
  return v;
}

Value Value::Array() {
  Value v;
  v.type = Type::Array;
  return v;
}

Value Value::Object() {
  Value v;
  v.type = Type::Object;
  return v;
}

const Value* Value::Find(const std::string& key) const {
  if (type != Type::Object) return nullptr;
  for (const auto& entry : object) {
    if (entry.first == key) return &entry.second;
  }
  return nullptr;
}

const std::string* Value::GetString(const std::string& key) const {
  const Value* value = Find(key);
  if (!value || !value->is_string()) return nullptr;
  return &value->string;
}

bool Value::GetBool(const std::string& key, bool fallback) const {
  const Value* value = Find(key);
  if (!value || !value->is_bool()) return fallback;
  return value->boolean;
}

double Value::GetNumber(const std::string& key, double fallback) const {
  const Value* value = Find(key);
  if (!value || !value->is_number()) return fallback;
  return value->number;
}

const std::vector<Value>* Value::GetArray(const std::string& key) const {
  const Value* value = Find(key);
  if (!value || !value->is_array()) return nullptr;
  return &value->array;
}

void Value::Set(const std::string& key, Value value) {
  if (type != Type::Object) {
    type = Type::Object;
    object.clear();
  }
  for (auto& entry : object) {
    if (entry.first == key) {
      entry.second = std::move(value);
      return;
    }
  }
  object.emplace_back(key, std::move(value));
}

void Value::Push(Value value) {
  if (type != Type::Array) {
    type = Type::Array;
    array.clear();
  }
  array.push_back(std::move(value));
}

namespace {

void AppendUtf8(std::string& out, uint32_t cp) {
  if (cp <= 0x7F) {
    out.push_back(static_cast<char>(cp));
  } else if (cp <= 0x7FF) {
    out.push_back(static_cast<char>(0xC0 | (cp >> 6)));
    out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
  } else if (cp <= 0xFFFF) {
    out.push_back(static_cast<char>(0xE0 | (cp >> 12)));
    out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
    out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
  } else {
    out.push_back(static_cast<char>(0xF0 | (cp >> 18)));
    out.push_back(static_cast<char>(0x80 | ((cp >> 12) & 0x3F)));
    out.push_back(static_cast<char>(0x80 | ((cp >> 6) & 0x3F)));
    out.push_back(static_cast<char>(0x80 | (cp & 0x3F)));
  }
}

class Parser {
 public:
  explicit Parser(const std::string& text) : text_(text) {}

  bool Parse(Value* out, std::string* error) {
    SkipWs();
    if (!ParseValue(out, 0)) {
      *error = error_.empty() ? "invalid json" : error_;
      return false;
    }
    SkipWs();
    if (pos_ != text_.size()) {
      *error = "trailing characters after json value";
      return false;
    }
    return true;
  }

 private:
  bool Fail(const std::string& message) {
    if (error_.empty()) error_ = message;
    return false;
  }

  void SkipWs() {
    while (pos_ < text_.size()) {
      char c = text_[pos_];
      if (c == ' ' || c == '\t' || c == '\n' || c == '\r') {
        ++pos_;
      } else {
        break;
      }
    }
  }

  bool ParseValue(Value* out, int depth) {
    if (depth > 64) return Fail("json nested too deeply");
    if (pos_ >= text_.size()) return Fail("unexpected end of json");
    char c = text_[pos_];
    if (c == '{') return ParseObject(out, depth);
    if (c == '[') return ParseArray(out, depth);
    if (c == '"') {
      std::string s;
      if (!ParseString(&s)) return false;
      *out = Value::String(std::move(s));
      return true;
    }
    if (c == 't') return ParseLiteral("true", Value::Bool(true), out);
    if (c == 'f') return ParseLiteral("false", Value::Bool(false), out);
    if (c == 'n') return ParseLiteral("null", Value::Null(), out);
    if (c == '-' || (c >= '0' && c <= '9')) return ParseNumber(out);
    return Fail("unexpected character in json");
  }

  bool ParseLiteral(const char* literal, Value value, Value* out) {
    size_t len = std::char_traits<char>::length(literal);
    if (text_.compare(pos_, len, literal) != 0) return Fail("invalid json literal");
    pos_ += len;
    *out = std::move(value);
    return true;
  }

  bool ParseObject(Value* out, int depth) {
    ++pos_;
    Value obj = Value::Object();
    SkipWs();
    if (pos_ < text_.size() && text_[pos_] == '}') {
      ++pos_;
      *out = std::move(obj);
      return true;
    }
    while (true) {
      SkipWs();
      if (pos_ >= text_.size() || text_[pos_] != '"') return Fail("expected object key");
      std::string key;
      if (!ParseString(&key)) return false;
      SkipWs();
      if (pos_ >= text_.size() || text_[pos_] != ':') return Fail("expected ':' in json object");
      ++pos_;
      SkipWs();
      Value member;
      if (!ParseValue(&member, depth + 1)) return false;
      obj.Set(key, std::move(member));
      SkipWs();
      if (pos_ >= text_.size()) return Fail("unterminated json object");
      if (text_[pos_] == ',') {
        ++pos_;
        continue;
      }
      if (text_[pos_] == '}') {
        ++pos_;
        *out = std::move(obj);
        return true;
      }
      return Fail("expected ',' or '}' in json object");
    }
  }

  bool ParseArray(Value* out, int depth) {
    ++pos_;
    Value arr = Value::Array();
    SkipWs();
    if (pos_ < text_.size() && text_[pos_] == ']') {
      ++pos_;
      *out = std::move(arr);
      return true;
    }
    while (true) {
      SkipWs();
      Value item;
      if (!ParseValue(&item, depth + 1)) return false;
      arr.Push(std::move(item));
      SkipWs();
      if (pos_ >= text_.size()) return Fail("unterminated json array");
      if (text_[pos_] == ',') {
        ++pos_;
        continue;
      }
      if (text_[pos_] == ']') {
        ++pos_;
        *out = std::move(arr);
        return true;
      }
      return Fail("expected ',' or ']' in json array");
    }
  }

  bool ParseHex4(uint32_t* out) {
    if (pos_ + 4 > text_.size()) return Fail("truncated unicode escape");
    uint32_t value = 0;
    for (int i = 0; i < 4; ++i) {
      char c = text_[pos_++];
      value <<= 4;
      if (c >= '0' && c <= '9') {
        value |= static_cast<uint32_t>(c - '0');
      } else if (c >= 'a' && c <= 'f') {
        value |= static_cast<uint32_t>(c - 'a' + 10);
      } else if (c >= 'A' && c <= 'F') {
        value |= static_cast<uint32_t>(c - 'A' + 10);
      } else {
        return Fail("invalid unicode escape");
      }
    }
    *out = value;
    return true;
  }

  bool ParseString(std::string* out) {
    if (text_[pos_] != '"') return Fail("expected string");
    ++pos_;
    std::string result;
    while (pos_ < text_.size()) {
      unsigned char c = static_cast<unsigned char>(text_[pos_++]);
      if (c == '"') {
        *out = std::move(result);
        return true;
      }
      if (c < 0x20) return Fail("control character in json string");
      if (c != '\\') {
        result.push_back(static_cast<char>(c));
        continue;
      }
      if (pos_ >= text_.size()) return Fail("truncated json escape");
      char esc = text_[pos_++];
      switch (esc) {
        case '"': result.push_back('"'); break;
        case '\\': result.push_back('\\'); break;
        case '/': result.push_back('/'); break;
        case 'b': result.push_back('\b'); break;
        case 'f': result.push_back('\f'); break;
        case 'n': result.push_back('\n'); break;
        case 'r': result.push_back('\r'); break;
        case 't': result.push_back('\t'); break;
        case 'u': {
          uint32_t cp = 0;
          if (!ParseHex4(&cp)) return false;
          if (cp >= 0xD800 && cp <= 0xDBFF) {
            if (pos_ + 2 > text_.size() || text_[pos_] != '\\' || text_[pos_ + 1] != 'u')
              return Fail("unpaired unicode surrogate");
            pos_ += 2;
            uint32_t low = 0;
            if (!ParseHex4(&low)) return false;
            if (low < 0xDC00 || low > 0xDFFF) return Fail("invalid unicode surrogate pair");
            cp = 0x10000 + ((cp - 0xD800) << 10) + (low - 0xDC00);
          } else if (cp >= 0xDC00 && cp <= 0xDFFF) {
            return Fail("unpaired unicode surrogate");
          }
          AppendUtf8(result, cp);
          break;
        }
        default:
          return Fail("invalid json escape");
      }
    }
    return Fail("unterminated json string");
  }

  bool ParseNumber(Value* out) {
    size_t start = pos_;
    if (text_[pos_] == '-') ++pos_;
    if (pos_ >= text_.size()) return Fail("invalid json number");
    if (text_[pos_] == '0') {
      ++pos_;
    } else if (text_[pos_] >= '1' && text_[pos_] <= '9') {
      while (pos_ < text_.size() && text_[pos_] >= '0' && text_[pos_] <= '9') ++pos_;
    } else {
      return Fail("invalid json number");
    }
    if (pos_ < text_.size() && text_[pos_] == '.') {
      ++pos_;
      if (pos_ >= text_.size() || text_[pos_] < '0' || text_[pos_] > '9')
        return Fail("invalid json fraction");
      while (pos_ < text_.size() && text_[pos_] >= '0' && text_[pos_] <= '9') ++pos_;
    }
    if (pos_ < text_.size() && (text_[pos_] == 'e' || text_[pos_] == 'E')) {
      ++pos_;
      if (pos_ < text_.size() && (text_[pos_] == '+' || text_[pos_] == '-')) ++pos_;
      if (pos_ >= text_.size() || text_[pos_] < '0' || text_[pos_] > '9')
        return Fail("invalid json exponent");
      while (pos_ < text_.size() && text_[pos_] >= '0' && text_[pos_] <= '9') ++pos_;
    }
    std::string token = text_.substr(start, pos_ - start);
    char* end = nullptr;
    double value = std::strtod(token.c_str(), &end);
    if (end != token.c_str() + token.size() || !std::isfinite(value))
      return Fail("invalid json number");
    *out = Value::Number(value);
    return true;
  }

  const std::string& text_;
  size_t pos_ = 0;
  std::string error_;
};

void DumpString(const std::string& s, std::string* out) {
  out->push_back('"');
  for (unsigned char c : s) {
    switch (c) {
      case '"': *out += "\\\""; break;
      case '\\': *out += "\\\\"; break;
      case '\b': *out += "\\b"; break;
      case '\f': *out += "\\f"; break;
      case '\n': *out += "\\n"; break;
      case '\r': *out += "\\r"; break;
      case '\t': *out += "\\t"; break;
      default:
        if (c < 0x20) {
          char buf[8];
          std::snprintf(buf, sizeof(buf), "\\u%04x", c);
          *out += buf;
        } else {
          out->push_back(static_cast<char>(c));
        }
    }
  }
  out->push_back('"');
}

void DumpValue(const Value& value, std::string* out) {
  switch (value.type) {
    case Value::Type::Null:
      *out += "null";
      break;
    case Value::Type::Bool:
      *out += value.boolean ? "true" : "false";
      break;
    case Value::Type::Number: {
      if (!std::isfinite(value.number)) {
        *out += "null";
        break;
      }
      char buf[40];
      std::snprintf(buf, sizeof(buf), "%.17g", value.number);
      *out += buf;
      break;
    }
    case Value::Type::String:
      DumpString(value.string, out);
      break;
    case Value::Type::Array: {
      out->push_back('[');
      for (size_t i = 0; i < value.array.size(); ++i) {
        if (i) out->push_back(',');
        DumpValue(value.array[i], out);
      }
      out->push_back(']');
      break;
    }
    case Value::Type::Object: {
      out->push_back('{');
      for (size_t i = 0; i < value.object.size(); ++i) {
        if (i) out->push_back(',');
        DumpString(value.object[i].first, out);
        out->push_back(':');
        DumpValue(value.object[i].second, out);
      }
      out->push_back('}');
      break;
    }
  }
}

}  // namespace

bool Parse(const std::string& text, Value* out, std::string* error) {
  Parser parser(text);
  return parser.Parse(out, error);
}

std::string Dump(const Value& value) {
  std::string out;
  DumpValue(value, &out);
  return out;
}

}  // namespace cyime::json
