cmake_minimum_required(VERSION 3.16)
project(openjiuwen_capi_examples LANGUAGES C CXX)

set(CMAKE_C_STANDARD 11)
set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

if(MSVC)
  # Example sources are UTF-8 (some contain CJK string literals); without
  # /utf-8 MSVC reads them under the system code page and breaks literals.
  add_compile_options(/utf-8)
endif()

set(OPENJIUWEN_CAPI_LIBRARY "" CACHE FILEPATH "Path to libopenjiuwen_capi")
if(NOT OPENJIUWEN_CAPI_LIBRARY)
  message(FATAL_ERROR "Set OPENJIUWEN_CAPI_LIBRARY to the built openjiuwen_capi library")
endif()

add_library(OpenJiuwen::C UNKNOWN IMPORTED)
set_target_properties(OpenJiuwen::C PROPERTIES
  IMPORTED_LOCATION "${OPENJIUWEN_CAPI_LIBRARY}"
  INTERFACE_INCLUDE_DIRECTORIES "${CMAKE_CURRENT_SOURCE_DIR}/capi_include")

add_library(openjiuwen_cpp INTERFACE)
add_library(OpenJiuwen::CXX ALIAS openjiuwen_cpp)
target_include_directories(openjiuwen_cpp INTERFACE "${CMAKE_CURRENT_SOURCE_DIR}/capi_include")
target_link_libraries(openjiuwen_cpp INTERFACE OpenJiuwen::C)

add_executable(openjiuwen_c_lifecycle examples/c/lifecycle.c)
target_link_libraries(openjiuwen_c_lifecycle PRIVATE OpenJiuwen::C)

add_executable(openjiuwen_cpp_lifecycle examples/cpp/lifecycle.cpp)
target_link_libraries(openjiuwen_cpp_lifecycle PRIVATE OpenJiuwen::CXX)

add_executable(openjiuwen_cpp_stream examples/cpp/react_stream.cpp)
target_link_libraries(openjiuwen_cpp_stream PRIVATE OpenJiuwen::CXX)

add_executable(openjiuwen_cpp_callback_tool examples/cpp/callback_tool.cpp)
target_link_libraries(openjiuwen_cpp_callback_tool PRIVATE OpenJiuwen::CXX)

add_executable(openjiuwen_c_a2a_loopback examples/cpp/a2a_loopback.cpp)
target_link_libraries(openjiuwen_c_a2a_loopback PRIVATE OpenJiuwen::C)

add_executable(openjiuwen_c_a2a_duplex_loopback examples/cpp/a2a_duplex_loopback.cpp)
target_link_libraries(openjiuwen_c_a2a_duplex_loopback PRIVATE OpenJiuwen::C)

option(OPENJIUWEN_BUILD_GATEWAY_EXAMPLE "Build GatewayHost consumer (requires gateway-wechat capi)" OFF)
if(OPENJIUWEN_BUILD_GATEWAY_EXAMPLE)
  add_executable(openjiuwen_gateway_host examples/cpp/gateway_host.cpp cpp/src/gateway_bridge.cpp)
  target_compile_definitions(openjiuwen_gateway_host PRIVATE JIUWEN_SHIM_BUILD)
  target_include_directories(openjiuwen_gateway_host PRIVATE "${CMAKE_CURRENT_SOURCE_DIR}/include")
  target_link_libraries(openjiuwen_gateway_host PRIVATE OpenJiuwen::C)
endif()
