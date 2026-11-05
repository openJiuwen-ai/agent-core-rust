#pragma once
#include <string>

#include "matcher.h"
#if defined(_WIN32)
#if defined(JIUWEN_SHIM_BUILD)
#define OPENJIUWEN_MATCHER_CPP_API __declspec(dllexport)
#else
#define OPENJIUWEN_MATCHER_CPP_API __declspec(dllimport)
#endif
#else
#define OPENJIUWEN_MATCHER_CPP_API __attribute__((visibility("default")))
#endif
namespace jiuwen {
// Host 串行调用包装对象；C 回调必须允许多线程并发。对象只管理
// matcher，不执行工具。
class OPENJIUWEN_MATCHER_CPP_API MatcherRegistry final {
 public:
  MatcherRegistry();
  ~MatcherRegistry();
  MatcherRegistry(const MatcherRegistry&) = delete;
  MatcherRegistry& operator=(const MatcherRegistry&) = delete;
  int Register(const std::string& id, int priority,
               const openjiuwen_task_matcher_callbacks& callbacks);
  int Remove(const std::string& id);
  int Clear();
  int List(std::string& output);
  int RunWithPriorityWait(const std::string& query, const std::string& context,
                          std::string& output);
  int BuildToolCalls(const std::string& result, const std::string& context,
                     const std::string& task, std::string& output);
  int BuildAssistantMessage(const std::string& result, const std::string& calls,
                            std::string& output);
  const std::string& LastError() const;
  static int JsonOutput(const std::string& value, openjiuwen_owned_json* output,
                        openjiuwen_error* error);

 private:
  int Finish(int status, openjiuwen_error& error,
             openjiuwen_owned_json* output = nullptr,
             std::string* result = nullptr);
  openjiuwen_matcher_registry* registry_ = nullptr;
  std::string error_;
};
}  // namespace jiuwen
#undef OPENJIUWEN_MATCHER_CPP_API
