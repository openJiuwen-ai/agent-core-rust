cmake_minimum_required(VERSION 3.20)
project(jiuwen_core_shim LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

set(JIUWEN_LITE_INCLUDE "" CACHE PATH
    "jiuwen-lite/include directory from the tvservice tree")
set(NLOHMANN_INCLUDE "" CACHE PATH
    "Directory containing nlohmann/json.hpp")
set(OPENJIUWEN_CAPI_INCLUDE "${CMAKE_CURRENT_LIST_DIR}/../include" CACHE PATH
    "openjiuwen C API include directory")
set(OPENJIUWEN_CAPI_LIBRARY "" CACHE FILEPATH
    "Built openjiuwen_capi shared/import library")

if(NOT EXISTS "${JIUWEN_LITE_INCLUDE}/Agent.h")
  message(FATAL_ERROR "JIUWEN_LITE_INCLUDE must point at jiuwen-lite/include")
endif()
if(NOT EXISTS "${NLOHMANN_INCLUDE}/nlohmann/json.hpp")
  message(FATAL_ERROR "NLOHMANN_INCLUDE must contain nlohmann/json.hpp")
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
  src/component_bridge.cpp
  src/message.cpp
  src/prompt_hook_bridge.cpp
  src/registry.cpp
  src/tool_bridge.cpp
  src/trace_bridge.cpp
  src/workflow_bridge.cpp
)

add_library(jiuwen_core_shim SHARED ${SHIM_SOURCES})
set_target_properties(jiuwen_core_shim PROPERTIES WINDOWS_EXPORT_ALL_SYMBOLS ON)
target_compile_definitions(jiuwen_core_shim PRIVATE JIUWEN_SHIM_BUILD)
target_include_directories(jiuwen_core_shim PRIVATE
  "${CMAKE_CURRENT_LIST_DIR}/src"
  "${JIUWEN_LITE_INCLUDE}"
  "${CMAKE_CURRENT_LIST_DIR}/include"
  "${OPENJIUWEN_CAPI_INCLUDE}"
  "${NLOHMANN_INCLUDE}"
  "${NLOHMANN_INCLUDE}/nlohmann"
)
target_link_libraries(jiuwen_core_shim PRIVATE "${OPENJIUWEN_CAPI_LIBRARY}")

if(WIN32)
  target_compile_definitions(jiuwen_core_shim PRIVATE _CRT_SECURE_NO_WARNINGS NOMINMAX JIUWEN_SHIM_BUILD)
  target_compile_options(jiuwen_core_shim PRIVATE /utf-8)
else()
  target_compile_options(jiuwen_core_shim PRIVATE -fPIC -fvisibility=hidden)
  target_link_libraries(jiuwen_core_shim PRIVATE ${CMAKE_DL_LIBS})
  set_target_properties(jiuwen_core_shim PROPERTIES
    BUILD_RPATH "$ORIGIN"
    INSTALL_RPATH "$ORIGIN")
endif()

add_executable(shim_selftest tools/shim_selftest.cpp)
target_include_directories(shim_selftest PRIVATE
  "${JIUWEN_LITE_INCLUDE}"
  "${CMAKE_CURRENT_LIST_DIR}/include"
  "${OPENJIUWEN_CAPI_INCLUDE}"
  "${NLOHMANN_INCLUDE}"
  "${NLOHMANN_INCLUDE}/nlohmann"
)
target_link_libraries(shim_selftest PRIVATE jiuwen_core_shim "${OPENJIUWEN_CAPI_LIBRARY}")
if(WIN32)
  target_compile_definitions(shim_selftest PRIVATE _CRT_SECURE_NO_WARNINGS NOMINMAX)
  target_compile_options(shim_selftest PRIVATE /utf-8)
endif()

enable_testing()
add_test(NAME shim_selftest COMMAND shim_selftest)
