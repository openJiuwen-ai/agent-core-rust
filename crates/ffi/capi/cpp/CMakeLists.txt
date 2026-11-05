cmake_minimum_required(VERSION 3.20)
project(jiuwen_core LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

# The public legacy-C++ headers live at the crate top level (include/),
# next to the C ABI's capi_include/ — they are the deliverable interface,
# not an implementation detail of the shim.
set(SHIM_INCLUDE "${CMAKE_CURRENT_LIST_DIR}/../include")
set(OPENJIUWEN_CAPI_INCLUDE "${CMAKE_CURRENT_LIST_DIR}/../capi_include" CACHE PATH
    "openjiuwen C API include directory")
set(OPENJIUWEN_CAPI_LIBRARY "" CACHE FILEPATH
    "Built openjiuwen_capi static library (staticlib; merged into the shim)")

if(NOT EXISTS "${SHIM_INCLUDE}/Agent.h")
  message(FATAL_ERROR "Missing vendored jiuwen-lite headers in include/")
endif()
if(NOT EXISTS "${SHIM_INCLUDE}/nlohmann/json.hpp")
  message(FATAL_ERROR "Missing vendored nlohmann/json single header")
endif()
if(NOT EXISTS "${OPENJIUWEN_CAPI_INCLUDE}/openjiuwen/openjiuwen.h")
  message(FATAL_ERROR "OPENJIUWEN_CAPI_INCLUDE is missing openjiuwen/openjiuwen.h")
endif()
if(NOT OPENJIUWEN_CAPI_LIBRARY OR NOT EXISTS "${OPENJIUWEN_CAPI_LIBRARY}")
  message(FATAL_ERROR "Set OPENJIUWEN_CAPI_LIBRARY to the built CAPI library")
endif()

set(SHIM_SOURCES
  src/agent_bridge.cpp
  src/anyvalue.cpp
  src/arkts_bridge.cpp
  src/component_bridge.cpp
  src/message.cpp
  src/prompt_hook_bridge.cpp
  src/registry.cpp
  src/tool_bridge.cpp
  src/trace_bridge.cpp
  src/workflow_bridge.cpp
)

add_library(jiuwen_core SHARED ${SHIM_SOURCES})
option(JIUWEN_SHIM_MATCHER "Link MatcherRegistry (requires capi duplex_agent)" OFF)
if(JIUWEN_SHIM_MATCHER)
  target_sources(jiuwen_core PRIVATE src/matcher_bridge.cpp)
  target_include_directories(jiuwen_core PUBLIC "${OPENJIUWEN_CAPI_INCLUDE}")
endif()
option(JIUWEN_SHIM_GATEWAY "Link GatewayHost (requires capi gateway-wechat)" OFF)
if(JIUWEN_SHIM_GATEWAY)
  target_sources(jiuwen_core PRIVATE src/gateway_bridge.cpp)
  target_include_directories(jiuwen_core PUBLIC "${OPENJIUWEN_CAPI_INCLUDE}")
endif()
set_target_properties(jiuwen_core PROPERTIES
  OUTPUT_NAME "jiuwen_core.z"
  WINDOWS_EXPORT_ALL_SYMBOLS ON)
target_compile_definitions(jiuwen_core PRIVATE JIUWEN_SHIM_BUILD)
target_include_directories(jiuwen_core PUBLIC "${SHIM_INCLUDE}" PRIVATE
  "${CMAKE_CURRENT_LIST_DIR}/src"
  "${OPENJIUWEN_CAPI_INCLUDE}"
)
target_link_libraries(jiuwen_core PRIVATE "${OPENJIUWEN_CAPI_LIBRARY}")

if(WIN32)
  target_compile_definitions(jiuwen_core PRIVATE _CRT_SECURE_NO_WARNINGS NOMINMAX JIUWEN_SHIM_BUILD
    # The capi staticlib is linked in, not the DLL import library.
    OPENJIUWEN_CAPI_STATIC)
  target_compile_options(jiuwen_core PRIVATE /utf-8)
  # The Rust staticlib records no import directives of its own; supply the
  # system libraries the Rust runtime needs. Unreferenced import libs create
  # no DLL dependency, so a superset is safe.
  target_link_libraries(jiuwen_core PRIVATE
    ws2_32 advapi32 userenv bcrypt ntdll dbghelp)
else()
  target_compile_options(jiuwen_core PRIVATE -fPIC -fvisibility=hidden)
  # capi is merged statically: hide every symbol coming from static archives
  # so the export face stays exactly the shim headers' SET_VISIBLE set.
  target_link_options(jiuwen_core PRIVATE "LINKER:--exclude-libs,ALL")
  find_package(Threads REQUIRED)
  target_link_libraries(jiuwen_core PRIVATE Threads::Threads m ${CMAKE_DL_LIBS})
  set_target_properties(jiuwen_core PROPERTIES
    BUILD_RPATH "$ORIGIN"
    INSTALL_RPATH "$ORIGIN")
endif()

add_executable(shim_selftest tools/shim_selftest.cpp)
target_link_libraries(shim_selftest PRIVATE jiuwen_core)
if(WIN32)
  target_compile_definitions(shim_selftest PRIVATE _CRT_SECURE_NO_WARNINGS NOMINMAX)
  target_compile_options(shim_selftest PRIVATE /utf-8)
endif()

enable_testing()
add_test(NAME shim_selftest COMMAND shim_selftest)

add_executable(api_regression tools/api_regression.cpp)
target_link_libraries(api_regression PRIVATE jiuwen_core)
if(WIN32)
  target_compile_definitions(api_regression PRIVATE _CRT_SECURE_NO_WARNINGS NOMINMAX)
  target_compile_options(api_regression PRIVATE /utf-8)
endif()
add_test(NAME api_regression COMMAND api_regression)
set_tests_properties(api_regression PROPERTIES TIMEOUT 60)
