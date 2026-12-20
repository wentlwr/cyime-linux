#ifndef CYIME_NATIVE_JSON_H_
#define CYIME_NATIVE_JSON_H_

#include <string>
#include <utility>
#include <vector>

namespace cyime::json {

class Value {
 public:
  enum class Type { Null, Bool, Number, String, Array, Object };

  Type type = Type::Null;
  bool boolean = false;
  double number = 0.0;
  std::string string;
  std::vector<Value> array;
  std::vector<std::pair<std::string, Value>> object;

  static Value Null() { return Value(); }
  static Value Bool(bool value);
  static Value Number(double value);
  static Value String(std::string value);
  static Value Array();
  static Value Object();

  bool is_null() const { return type == Type::Null; }
  bool is_bool() const { return type == Type::Bool; }
  bool is_number() const { return type == Type::Number; }
  bool is_string() const { return type == Type::String; }
  bool is_array() const { return type == Type::Array; }
  bool is_object() const { return type == Type::Object; }

  const Value* Find(const std::string& key) const;
  const std::string* GetString(const std::string& key) const;
  bool GetBool(const std::string& key, bool fallback) const;
  double GetNumber(const std::string& key, double fallback) const;
  const std::vector<Value>* GetArray(const std::string& key) const;

  void Set(const std::string& key, Value value);
  void Push(Value value);
};

bool Parse(const std::string& text, Value* out, std::string* error);
std::string Dump(const Value& value);

}  // namespace cyime::json

#endif
