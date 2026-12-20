cmake_minimum_required(VERSION 3.16)
project(cyime_native LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)

option(CYIME_NATIVE_BUILD_TESTS "Build the cyime_native self tests" ON)

add_library(cyime_native STATIC
  src/json.cc
  src/spelling.cc
  src/calculus.cc
  src/algebra.cc
  src/algebra_by_part.cc
  src/full_pinyin_aux.cc
  src/full_pinyin_tail.cc
  src/sentence_score.cc
  src/cyime_native.cc
)
target_include_directories(cyime_native PUBLIC ${CMAKE_CURRENT_SOURCE_DIR}/include)
target_include_directories(cyime_native PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/src)
set_target_properties(cyime_native PROPERTIES POSITION_INDEPENDENT_CODE ON)
if(NOT MSVC)
  target_compile_options(cyime_native PRIVATE -Wall -Wextra -Wpedantic)
endif()

if(CYIME_NATIVE_BUILD_TESTS)
  enable_testing()
  add_executable(cyime_native_test tests/cyime_native_test.cc)
  target_link_libraries(cyime_native_test PRIVATE cyime_native)
  target_include_directories(cyime_native_test PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/src)
  if(NOT MSVC)
    target_compile_options(cyime_native_test PRIVATE -Wall -Wextra -Wpedantic)
  endif()
  add_test(NAME cyime_native_test COMMAND cyime_native_test)
endif()
