#include "openjiuwen/Matcher.hpp"
namespace {
openjiuwen_string_view Sv(const std::string& s) {
  return {reinterpret_cast<const uint8_t*>(s.data()), s.size()};
}
openjiuwen_json_view Jv(const std::string& s) {
  return {reinterpret_cast<const uint8_t*>(s.data()), s.size()};
}
}  // namespace
namespace jiuwen {
MatcherRegistry::MatcherRegistry() {
  openjiuwen_error e{};
  Finish(openjiuwen_matcher_registry_new(&registry_, &e), e);
}
MatcherRegistry::~MatcherRegistry() {
  openjiuwen_matcher_registry_free(registry_);
}
int MatcherRegistry::Finish(int rc, openjiuwen_error& e,
                            openjiuwen_owned_json* out, std::string* result) {
  error_.clear();
  if (rc && e.message.data)
    error_.assign(reinterpret_cast<const char*>(e.message.data),
                  e.message.size);
  if (result) {
    result->clear();
    if (!rc && out && out->data)
      result->assign(reinterpret_cast<const char*>(out->data), out->size);
  }
  if (out) openjiuwen_owned_json_free(out);
  openjiuwen_error_free(&e);
  return rc;
}
int MatcherRegistry::Register(const std::string& id, int priority,
                              const openjiuwen_task_matcher_callbacks& cb) {
  openjiuwen_error e{};
  return Finish(openjiuwen_matcher_registry_register(registry_, Sv(id),
                                                     priority, &cb, &e),
                e);
}
int MatcherRegistry::Remove(const std::string& id) {
  openjiuwen_error e{};
  return Finish(openjiuwen_matcher_registry_remove(registry_, Sv(id), &e), e);
}
int MatcherRegistry::Clear() {
  openjiuwen_error e{};
  return Finish(openjiuwen_matcher_registry_clear(registry_, &e), e);
}
int MatcherRegistry::List(std::string& result) {
  openjiuwen_error e{};
  openjiuwen_owned_json out{};
  return Finish(openjiuwen_matcher_registry_list(registry_, &out, &e), e, &out,
                &result);
}
int MatcherRegistry::RunWithPriorityWait(const std::string& query,
                                         const std::string& context,
                                         std::string& result) {
  openjiuwen_error e{};
  openjiuwen_owned_json out{};
  return Finish(openjiuwen_matcher_run_with_priority_wait(
                    registry_, Sv(query), Jv(context), &out, &e),
                e, &out, &result);
}
int MatcherRegistry::BuildToolCalls(const std::string& result,
                                    const std::string& context,
                                    const std::string& task,
                                    std::string& calls) {
  openjiuwen_error e{};
  openjiuwen_owned_json out{};
  return Finish(openjiuwen_matcher_build_tool_calls(
                    registry_, Jv(result), Jv(context), Jv(task), &out, &e),
                e, &out, &calls);
}
int MatcherRegistry::BuildAssistantMessage(const std::string& result,
                                           const std::string& calls,
                                           std::string& message) {
  openjiuwen_error e{};
  openjiuwen_owned_json out{};
  return Finish(openjiuwen_matcher_build_assistant_message(
                    registry_, Jv(result), Jv(calls), &out, &e),
                e, &out, &message);
}
const std::string& MatcherRegistry::LastError() const { return error_; }
int MatcherRegistry::JsonOutput(const std::string& value,
                                openjiuwen_owned_json* out,
                                openjiuwen_error* error) {
  return openjiuwen_owned_json_clone(Jv(value), out, error);
}
}  // namespace jiuwen
